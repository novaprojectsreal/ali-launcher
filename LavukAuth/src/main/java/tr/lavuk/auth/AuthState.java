package tr.lavuk.auth;

import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

final class AuthState {
    final AttemptLimiter limiter = new AttemptLimiter();
    final ChallengeRegistry challenges = new ChallengeRegistry();
    final SessionRegistry sessions = new SessionRegistry();

    static final class AttemptLimiter {
        private final Map<String, Window> windows = new HashMap<>();

        synchronized boolean permit(String key, int maximum, int seconds, long now) {
            Window current = windows.get(key);
            if (current == null || now - current.startedAt >= seconds) {
                if (windows.size() > 20_000) windows.clear();
                windows.put(key, new Window(now, 1));
                return true;
            }
            if (current.count >= maximum) return false;
            current.count++;
            return true;
        }

        synchronized void cleanup(long now) {
            long cutoff = now - 3600;
            windows.entrySet().removeIf(entry -> entry.getValue().startedAt < cutoff);
        }

        private static final class Window {
            final long startedAt;
            int count;

            Window(long startedAt, int count) {
                this.startedAt = startedAt;
                this.count = count;
            }
        }
    }

    static final class ChallengeRegistry {
        private final Map<String, Challenge> values = new ConcurrentHashMap<>();

        void put(String key, Challenge value) {
            values.put(key, value);
        }

        boolean consume(String key, String username, String ip, long now) {
            Challenge challenge = values.remove(key);
            return challenge != null && challenge.expiresAt > now
                    && challenge.ip.equals(ip)
                    && challenge.username.equalsIgnoreCase(username);
        }

        void cleanup(long now) {
            values.entrySet().removeIf(entry -> entry.getValue().expiresAt <= now);
        }

        int size() {
            return values.size();
        }
    }

    static final class SessionRegistry {
        private final Map<String, Session> values = new ConcurrentHashMap<>();

        void put(String tokenHash, Session session) {
            values.put(tokenHash, session);
        }

        Session get(String tokenHash, long now) {
            Session session = values.get(tokenHash);
            if (session != null && session.expiresAt <= now) {
                values.remove(tokenHash, session);
                return null;
            }
            return session;
        }

        void revoke(String tokenHash) {
            values.remove(tokenHash);
        }

        void clear() {
            values.clear();
        }

        void cleanup(long now) {
            values.entrySet().removeIf(entry -> entry.getValue().expiresAt <= now);
        }

        int size() {
            return values.size();
        }
    }

    record Challenge(String username, String ip, long expiresAt) { }
    record Session(String username, long expiresAt) { }
}
