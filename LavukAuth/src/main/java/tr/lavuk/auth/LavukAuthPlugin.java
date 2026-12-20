package tr.lavuk.auth;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import com.velocitypowered.api.event.Subscribe;
import com.velocitypowered.api.event.proxy.ProxyInitializeEvent;
import com.velocitypowered.api.event.proxy.ProxyShutdownEvent;
import com.velocitypowered.api.plugin.annotation.DataDirectory;
import com.velocitypowered.api.plugin.Plugin;
import com.velocitypowered.api.proxy.ProxyServer;
import org.yaml.snakeyaml.LoaderOptions;
import org.yaml.snakeyaml.Yaml;
import org.yaml.snakeyaml.constructor.SafeConstructor;

import java.io.IOException;
import java.io.InputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.time.Instant;
import java.util.Base64;
import java.util.HashMap;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.logging.Logger;

@Plugin(id = "lavukauth", name = "LavukAuth", version = "1.0.0")
public final class LavukAuthPlugin {
    private static final String BASE_PATH = "/api/v1/auth";
    private static final int MAX_BODY_BYTES = 8192;
    private final ProxyServer proxy;
    private final Logger logger;
    private final Path dataDirectory;
    private final ObjectMapper json = new ObjectMapper();
    private final SecureRandom random = new SecureRandom();
    private final AuthState authState = new AuthState();
    private volatile HttpServerHandle server;
    private volatile Config config;

    public LavukAuthPlugin(ProxyServer proxy, Logger logger, @DataDirectory Path dataDirectory) {
        this.proxy = proxy;
        this.logger = logger;
        this.dataDirectory = dataDirectory;
    }

    @Subscribe
    public void onInitialize(ProxyInitializeEvent event) {
        try {
            config = loadConfig();
            if (!"127.0.0.1".equals(config.host) && !"::1".equals(config.host)) {
                throw new IllegalArgumentException("HTTP listener must bind to loopback.");
            }
            server = HttpServerHandle.start(this, config);
            logger.info("LavukAuth API is listening on loopback. HTTPS must be provided by a reverse proxy.");
            if (!limboAuthAvailable()) {
                logger.severe("LimboAuth public API was not found. Authentication will fail closed until a supported installation is available.");
            }
        } catch (Exception exception) {
            logger.severe("LavukAuth could not start its local API: " + exception.getMessage());
        }
    }

    @Subscribe
    public void onShutdown(ProxyShutdownEvent event) {
        HttpServerHandle current = server;
        if (current != null) current.close();
        server = null;
        authState.sessions.clear();
    }

    private Config loadConfig() throws IOException {
        Files.createDirectories(dataDirectory);
        Path configPath = dataDirectory.resolve("config.yml");
        if (!Files.exists(configPath)) {
            try (InputStream template = LavukAuthPlugin.class.getResourceAsStream("/config.yml")) {
                if (template == null) throw new IOException("Bundled config.yml is missing.");
                Files.copy(template, configPath);
            }
        }
        try (InputStream input = Files.newInputStream(configPath)) {
            Object loaded = new Yaml(new SafeConstructor(new LoaderOptions())).load(input);
            if (!(loaded instanceof Map<?, ?> root)) throw new IOException("config.yml is invalid.");
            Map<?, ?> http = mapAt(root, "http");
            Map<?, ?> security = mapAt(root, "security");
            String host = stringAt(http, "host", "127.0.0.1");
            int port = intAt(http, "port", 8765, 1, 65535);
            int sessionSeconds = intAt(http, "session-seconds", 900, 60, 3600);
            int challengeSeconds = intAt(security, "challenge-seconds", 60, 15, 300);
            int ipAttempts = intAt(security, "ip-attempts-per-minute", 12, 1, 60);
            int accountAttempts = intAt(security, "account-attempts-per-window", 5, 1, 20);
            int accountWindow = intAt(security, "account-window-seconds", 300, 60, 3600);
            boolean trustProxy = booleanAt(http, "trust-proxy-headers", false);
            return new Config(host, port, sessionSeconds, challengeSeconds, ipAttempts,
                    accountAttempts, accountWindow, trustProxy);
        }
    }

    private static Map<?, ?> mapAt(Map<?, ?> root, String key) throws IOException {
        Object value = root.get(key);
        if (value instanceof Map<?, ?> map) return map;
        throw new IOException("Missing config section: " + key);
    }

    private static String stringAt(Map<?, ?> map, String key, String fallback) {
        Object value = map.get(key);
        return value instanceof String text ? text : fallback;
    }

    private static int intAt(Map<?, ?> map, String key, int fallback, int min, int max)
            throws IOException {
        Object value = map.get(key);
        if (value == null) return fallback;
        if (!(value instanceof Number number)) throw new IOException("Invalid config number: " + key);
        int result = number.intValue();
        if (result < min || result > max) throw new IOException("Config out of range: " + key);
        return result;
    }

    private static boolean booleanAt(Map<?, ?> map, String key, boolean fallback) {
        Object value = map.get(key);
        return value instanceof Boolean flag ? flag : fallback;
    }

    private void handle(HttpExchange exchange) throws IOException {
        exchange.getResponseHeaders().set("Cache-Control", "no-store");
        exchange.getResponseHeaders().set("X-Content-Type-Options", "nosniff");
        exchange.getResponseHeaders().set("Content-Type", "application/json; charset=utf-8");
        try {
            InetAddress peer = exchange.getRemoteAddress().getAddress();
            if (peer == null || !peer.isLoopbackAddress()) {
                send(exchange, 403, Map.of("success", false));
                return;
            }
            String ip = clientAddress(exchange);
            String path = exchange.getRequestURI().getPath();
            String method = exchange.getRequestMethod();
            if ((BASE_PATH + "/challenge").equals(path) && "POST".equals(method)) {
                challenge(exchange, ip);
            } else if ((BASE_PATH + "/login").equals(path) && "POST".equals(method)) {
                login(exchange, ip);
            } else if ((BASE_PATH + "/session").equals(path) && "GET".equals(method)) {
                session(exchange);
            } else if ((BASE_PATH + "/logout").equals(path) && "POST".equals(method)) {
                logout(exchange);
            } else {
                send(exchange, 404, Map.of("success", false));
            }
        } catch (RequestTooLargeException exception) {
            send(exchange, 413, Map.of("success", false));
        } catch (InvalidRequestException exception) {
            send(exchange, 400, Map.of("success", false));
        } catch (Exception exception) {
            logger.warning("LavukAuth request failed: " + exception.getClass().getSimpleName());
            send(exchange, 500, Map.of("success", false));
        } finally {
            exchange.close();
        }
    }

    private String clientAddress(HttpExchange exchange) {
        if (!config.trustProxyHeaders) return exchange.getRemoteAddress().getAddress().getHostAddress();
        String forwarded = exchange.getRequestHeaders().getFirst("X-Forwarded-For");
        if (forwarded == null || forwarded.isBlank()) {
            return exchange.getRemoteAddress().getAddress().getHostAddress();
        }
        String first = forwarded.split(",", 2)[0].trim();
        if (!first.matches("[0-9a-fA-F:.]+")) {
            return exchange.getRemoteAddress().getAddress().getHostAddress();
        }
        try {
            return InetAddress.getByName(first).getHostAddress();
        } catch (Exception ignored) {
            return exchange.getRemoteAddress().getAddress().getHostAddress();
        }
    }

    private void challenge(HttpExchange exchange, String ip) throws IOException {
        long now = Instant.now().getEpochSecond();
        if (!authState.limiter.permit("ip:" + ip, config.ipAttemptsPerMinute, 60, now)) {
            send(exchange, 429, Map.of("success", false));
            return;
        }
        JsonNode body = readJson(exchange);
        String username = text(body, "username");
        if (username == null || username.isBlank() || username.length() > 64) {
            send(exchange, 400, Map.of("success", false));
            return;
        }
        cleanup();
        if (authState.challenges.size() >= 10_000) {
            send(exchange, 429, Map.of("success", false));
            return;
        }
        String nonce = randomToken(32);
        authState.challenges.put(hash(nonce), new AuthState.Challenge(
                username, ip, now + config.challengeSeconds));
        send(exchange, 200, Map.of("success", true, "nonce", nonce));
    }

    private void login(HttpExchange exchange, String ip) throws IOException {
        JsonNode body = readJson(exchange);
        String username = text(body, "username");
        String password = text(body, "password");
        String nonce = text(body, "nonce");
        if (username == null || password == null || nonce == null || username.isBlank()
                || password.isEmpty() || username.length() > 64 || password.length() > 256) {
            sendLoginFailure(exchange);
            return;
        }
        String accountKey = "account:" + username.toLowerCase(java.util.Locale.ROOT);
        long now = Instant.now().getEpochSecond();
        if (!authState.limiter.permit("ip:" + ip, config.ipAttemptsPerMinute, 60, now)
                || !authState.limiter.permit(accountKey, config.accountAttemptsPerWindow,
                config.accountWindowSeconds, now)) {
            send(exchange, 429, Map.of("success", false,
                    "message", "Adınız veya şifreniz yanlış."));
            return;
        }
        if (!authState.challenges.consume(hash(nonce), username, ip, now)) {
            sendLoginFailure(exchange);
            return;
        }
        if (!authenticateWithLimboAuth(username, password)) {
            sendLoginFailure(exchange);
            return;
        }
        if (authState.sessions.size() >= 50_000) {
            send(exchange, 503, Map.of("success", false));
            return;
        }
        String token = randomToken(32);
        long expiresAt = now + config.sessionSeconds;
        authState.sessions.put(hash(token), new AuthState.Session(username, expiresAt));
        send(exchange, 200, Map.of("success", true, "username", username,
                "token", token, "expires_at", expiresAt));
    }

    private void session(HttpExchange exchange) throws IOException {
        String token = bearer(exchange);
        AuthState.Session session = token == null ? null
                : authState.sessions.get(hash(token), Instant.now().getEpochSecond());
        if (session == null) {
            send(exchange, 401, Map.of("success", false));
            return;
        }
        send(exchange, 200, Map.of("success", true, "username", session.username()));
    }

    private void logout(HttpExchange exchange) throws IOException {
        String token = bearer(exchange);
        if (token != null) authState.sessions.revoke(hash(token));
        send(exchange, 200, Map.of("success", true));
    }

    private boolean authenticateWithLimboAuth(String username, String password) {
        try {
            Object plugin = proxy.getPluginManager().getPlugin("limboauth")
                    .map(this::pluginInstance).orElse(null);
            if (plugin == null) return false;
            ClassLoader loader = plugin.getClass().getClassLoader();
            Class<?> limboClass = Class.forName("net.elytrium.limboauth.LimboAuth", true, loader);
            Object dao = invokeNoArg(limboClass, plugin, "getPlayerDao");
            Class<?> handler = Class.forName(
                    "net.elytrium.limboauth.handler.AuthSessionHandler", true, loader);
            Object registeredPlayer = invokeStatic(handler, "fetchInfo", dao, username);
            if (registeredPlayer instanceof Optional<?> optional) {
                registeredPlayer = optional.orElse(null);
            }
            if (registeredPlayer == null) return false;
            return Boolean.TRUE.equals(invokeStatic(handler, "checkPassword",
                    password, registeredPlayer, dao));
        } catch (Exception exception) {
            logger.warning("LimboAuth API is missing or incompatible; login denied without database fallback.");
            return false;
        }
    }

    private Object pluginInstance(Object container) {
        try {
            Object result = container.getClass().getMethod("getInstance").invoke(container);
            if (result instanceof Optional<?> optional) return optional.orElse(null);
            return result;
        } catch (ReflectiveOperationException exception) {
            return null;
        }
    }

    private boolean limboAuthAvailable() {
        try {
            Object plugin = proxy.getPluginManager().getPlugin("limboauth")
                    .map(this::pluginInstance).orElse(null);
            if (plugin == null) return false;
            ClassLoader loader = plugin.getClass().getClassLoader();
            Class<?> limboClass = Class.forName("net.elytrium.limboauth.LimboAuth", false, loader);
            Class<?> handler = Class.forName(
                    "net.elytrium.limboauth.handler.AuthSessionHandler", false, loader);
            return findMethod(limboClass, "getPlayerDao", 0) != null
                    && findMethod(handler, "fetchInfo", 2) != null
                    && findMethod(handler, "checkPassword", 3) != null;
        } catch (Exception exception) {
            return false;
        }
    }

    private static Object invokeNoArg(Class<?> type, Object instance, String name) throws Exception {
        var method = findMethod(type, name, 0);
        if (method == null) throw new NoSuchMethodException(name);
        return method.invoke(java.lang.reflect.Modifier.isStatic(method.getModifiers()) ? null : instance);
    }

    private static Object invokeStatic(Class<?> type, String name, Object... args) throws Exception {
        for (var method : type.getMethods()) {
            if (!method.getName().equals(name) || method.getParameterCount() != args.length) continue;
            if (!java.lang.reflect.Modifier.isStatic(method.getModifiers())) continue;
            Class<?>[] parameters = method.getParameterTypes();
            boolean compatible = true;
            for (int i = 0; i < parameters.length; i++) {
                if (args[i] != null && !parameters[i].isInstance(args[i])) {
                    compatible = false;
                    break;
                }
            }
            if (compatible) return method.invoke(null, args);
        }
        throw new NoSuchMethodException(name);
    }

    private static java.lang.reflect.Method findMethod(Class<?> type, String name, int count) {
        for (var method : type.getMethods()) {
            if (method.getName().equals(name) && method.getParameterCount() == count) return method;
        }
        return null;
    }

    private JsonNode readJson(HttpExchange exchange) throws IOException {
        if (!"application/json".equalsIgnoreCase(exchange.getRequestHeaders()
                .getFirst("Content-Type"))) {
            throw new InvalidRequestException();
        }
        byte[] body = exchange.getRequestBody().readNBytes(MAX_BODY_BYTES + 1);
        if (body.length > MAX_BODY_BYTES) throw new RequestTooLargeException();
        try {
            return json.readTree(body);
        } catch (IOException exception) {
            throw new InvalidRequestException();
        }
    }

    private static String text(JsonNode body, String key) {
        JsonNode value = body == null ? null : body.get(key);
        return value != null && value.isTextual() ? value.textValue() : null;
    }

    private static String bearer(HttpExchange exchange) {
        String value = exchange.getRequestHeaders().getFirst("Authorization");
        if (value == null || !value.startsWith("Bearer ")) return null;
        String token = value.substring("Bearer ".length());
        return token.length() <= 256 ? token : null;
    }

    private void sendLoginFailure(HttpExchange exchange) throws IOException {
        send(exchange, 401, Map.of("success", false, "message",
                "Adınız veya şifreniz yanlış."));
    }

    private void send(HttpExchange exchange, int status, Object body) throws IOException {
        byte[] bytes = json.writeValueAsBytes(body);
        exchange.sendResponseHeaders(status, bytes.length);
        exchange.getResponseBody().write(bytes);
    }

    private String randomToken(int bytes) {
        byte[] value = new byte[bytes];
        random.nextBytes(value);
        return Base64.getUrlEncoder().withoutPadding().encodeToString(value);
    }

    private static String hash(String value) {
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256")
                    .digest(value.getBytes(StandardCharsets.UTF_8));
            return Base64.getEncoder().encodeToString(digest);
        } catch (Exception exception) {
            throw new IllegalStateException("SHA-256 is unavailable.", exception);
        }
    }

    private void cleanup() {
        long now = Instant.now().getEpochSecond();
        authState.challenges.cleanup(now);
        authState.sessions.cleanup(now);
        authState.limiter.cleanup(now);
    }

    private record Config(String host, int port, int sessionSeconds, int challengeSeconds,
                          int ipAttemptsPerMinute, int accountAttemptsPerWindow,
                          int accountWindowSeconds, boolean trustProxyHeaders) { }
    private record Challenge(String username, String ip, long expiresAt) { }
    private record Session(String username, long expiresAt) { }

    private static final class RequestTooLargeException extends IOException { }
    private static final class InvalidRequestException extends IOException { }

    private static final class HttpServerHandle {
        private final HttpServer httpServer;
        private final ExecutorService executor;

        private HttpServerHandle(HttpServer httpServer, ExecutorService executor) {
            this.httpServer = httpServer;
            this.executor = executor;
        }

        static HttpServerHandle start(LavukAuthPlugin plugin, Config config) throws IOException {
            HttpServer httpServer = HttpServer.create(
                    new InetSocketAddress(config.host, config.port), 64);
            ThreadPoolExecutor executor = new ThreadPoolExecutor(4, 8, 30,
                    TimeUnit.SECONDS, new ArrayBlockingQueue<>(128), runnable -> {
                Thread thread = new Thread(runnable, "lavukauth-http");
                thread.setDaemon(true);
                return thread;
            }, new ThreadPoolExecutor.CallerRunsPolicy());
            httpServer.createContext(BASE_PATH, plugin::handle);
            httpServer.setExecutor(executor);
            httpServer.start();
            return new HttpServerHandle(httpServer, executor);
        }

        void close() {
            httpServer.stop(1);
            executor.shutdownNow();
        }
    }
}
