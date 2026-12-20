import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./style.css";

const icon = (name, size = 20) => {
  const paths = {
    home: '<path d="m3 10 9-7 9 7v10a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z"/>',
    layers: '<path d="m12 3 9 5-9 5-9-5 9-5Z"/><path d="m3 12 9 5 9-5M3 16l9 5 9-5"/>',
    settings: '<circle cx="12" cy="12" r="3"/><path d="m19.4 15 .1.1 1.4 1.1-1.4 2.4-1.7-.7a8 8 0 0 1-1.5.9l-.3 1.8h-2.8l-.3-1.8a8 8 0 0 1-1.5-.9l-1.7.7-1.4-2.4 1.4-1.1a7 7 0 0 1 0-1.8l-1.4-1.1 1.4-2.4 1.7.7a8 8 0 0 1 1.5-.9l.3-1.8h2.8l.3 1.8a8 8 0 0 1 1.5.9l1.7-.7 1.4 2.4-1.4 1.1a7 7 0 0 1 0 1.8Z"/>',
    user: '<circle cx="12" cy="8" r="4"/><path d="M5 21a7 7 0 0 1 14 0"/>',
    arrow: '<path d="M7 17 17 7M7 7h10v10"/>',
    play: '<path d="m8 5 12 7-12 7z" fill="currentColor" stroke="none"/>',
    close: '<path d="m18 6-12 12M6 6l12 12"/>',
    minimize: '<path d="M5 12h14"/>',
    download: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5M12 15V3"/>',
    check: '<path d="m5 12 4 4L19 6"/>',
  };
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[name]}</svg>`;
};

const app = document.querySelector("#app");
localStorage.removeItem("ali.test-ui-session.v1");

let state = null;
let activeView = "home";
let launchInProgress = false;
let gameRunning = false;
let launchProgressText = "";

app.innerHTML = `
  <div class="shell">
    <aside class="sidebar">
      <div class="brand">
        <img class="brand-mark" src="/ali-mark.svg" alt="" />
        <div><div class="brand-name">ali<span>.</span></div><div class="brand-caption">HORIZON RUST CLIENT</div></div>
      </div>
      <div class="side-label">MENÜ</div>
      <nav class="navigation">
        <button class="nav-item active" data-view="home">${icon("home")}<span>Ana sayfa</span><span class="nav-dot"></span></button>
        <button class="nav-item" data-view="versions">${icon("layers")}<span>Sürümler</span></button>
      </nav>
      <div class="sidebar-bottom">
        <div class="sidebar-status"><span class="status-pulse"></span><span>Horizon hazır</span><span class="version-tag">v0.1</span></div>
        <button class="nav-item" data-view="settings">${icon("settings")}<span>Ayarlar</span></button>
        <div class="sidebar-foot">Rust istemcisiyle<br/>Minecraft 26.3.</div>
      </div>
    </aside>
    <main class="main">
      <header class="titlebar" data-tauri-drag-region>
        <div class="crumb">ALİ <span>/</span> <b id="crumb-view">ANA SAYFA</b></div>
        <div class="window-actions"><button class="window-btn" id="minimize" aria-label="Küçült">${icon("minimize", 16)}</button><button class="window-btn close-btn" id="close" aria-label="Kapat">${icon("close", 16)}</button></div>
      </header>
      <div class="content" id="content"></div>
    </main>
    <div class="toast-region" id="toast-region" aria-live="polite"></div>
  </div>`;

const content = document.querySelector("#content");
const toastRegion = document.querySelector("#toast-region");

function toast(message, type = "info") {
  const node = document.createElement("div");
  node.className = `toast ${type}`;
  node.textContent = message;
  toastRegion.append(node);
  setTimeout(() => node.remove(), 4800);
}

function renderHome() {
  content.innerHTML = `
    <section class="welcome-row">
      <div><div class="eyebrow"><span class="eyebrow-line"></span> MACERAN BURADA BAŞLIYOR</div><h1>Blokların dünyasına<br/>geri dön<span class="accent">.</span></h1><p class="welcome-copy">Dünyanı kur. Kendi yolunu çiz.</p></div>
      <div class="profile-chip" id="profile-chip">
      <div class="avatar">${icon("user", 18)}</div><div class="profile-copy"><span class="profile-label">RESMİ OYUN HESABI</span><span class="profile-name" id="profile-name">${state?.game_account_name ?? "Oturum gerekli"}</span></div>
      </div>
    </section>
    <section class="hero">
      <div class="hero-image"></div><div class="hero-grid"></div><div class="hero-vignette"></div>
      <div class="hero-content">
        <div class="release-pill"><span></span> HORIZON RUST CLIENT · 26.3</div>
        <h2>Minecraft<br/><strong>26.3</strong></h2>
        <p>Horizon'ın yerel Rust oyun istemcisi.<br/>Oyunu doğrudan ana menüde aç.</p>
        <div class="hero-meta"><span>${icon("layers", 15)} Native Rust</span><i></i><span>Java 25 hazırlık için</span></div>
      </div>
      <div class="hero-build">ALI<br/><span>EDITION</span></div>
      <div class="hero-coordinates">HORIZON <span>·</span> 26.3</div>
    </section>
    <section class="launch-row">
      <div class="launch-version"><div class="version-icon">${icon("layers", 19)}</div><div><span class="mini-label">OYNANACAK SÜRÜM</span><strong>Horizon Rust · Minecraft 26.3</strong></div><span class="release-status">RUST</span></div>
      <button class="launch-button" id="launch-button"><span class="launch-icon">${icon("play", 20)}</span><span id="launch-label">OYUNU BAŞLAT</span><span class="launch-key">↵</span></button>
    </section>
    <section class="bottom-grid">
      <article class="info-card install-card"><div class="card-icon green">${icon("download", 19)}</div><div class="card-text"><span class="mini-label">HORIZON MOD SİSTEMİ</span><strong>Yerel mod API'si</strong><span>Fabric ve Java modları bu istemcide çalışmaz</span></div><span class="card-arrow">${icon("arrow", 16)}</span></article>
      <article class="info-card account-card"><div class="card-icon dark">${icon("layers", 19)}</div><div class="card-text"><span class="mini-label">OYUN MENÜSÜ</span><strong>Minecraft ana menüsü</strong><span>Sunucu adresini oyun içinden kendin seç</span></div><span class="secure-mark">${icon("arrow", 15)}</span></article>
    </section>`;
  document.querySelector("#launch-button").addEventListener("click", launch);
  updateLaunchButton();
}

function renderSettings() {
  content.innerHTML = `
    <div class="page-heading"><div class="eyebrow"><span class="eyebrow-line"></span> KİŞİSELLEŞTİR</div><h1>Ayarlar<span class="accent">.</span></h1><p>Launcher'ını kendi oyun düzenine göre ayarla.</p></div>
    <div class="settings-grid">
      <section class="settings-card"><div class="settings-card-head"><div class="card-icon green">${icon("user", 19)}</div><div><span class="mini-label">OYUNCU PROFİLİ</span><h2>Aktif hesap</h2></div></div>
        <p class="settings-description">Çevrimiçi oyun için sahip olduğun Minecraft: Java Edition hesabının resmi oturumu gerekir. Oturum launcher tarafından taklit edilmez.</p>
        <div class="field-actions"><span class="saved-state">${state?.game_account_name ?? "Resmi oyun oturumu bulunamadı"}</span></div>
      </section>
      <section class="settings-card"><div class="settings-card-head"><div class="card-icon dark">${icon("layers", 19)}</div><div><span class="mini-label">JAVA RUNTIME</span><h2>Java yolu</h2></div></div>
        <p class="settings-description">Horizon oyunu Rust ile çalışır. İlk resmi oyun verisi hazırlığında Java 25 gerekir; PATH'te yoksa java.exe yolunu belirt.</p>
        <label class="field-label" for="java-path">JAVA 25 ÇALIŞTIRILABİLİR DOSYASI</label><input id="java-path" class="text-field" type="text" spellcheck="false" placeholder="C:\\Program Files\\Java\\jdk-25\\bin\\java.exe" />
        <p class="field-help">Ayar boşsa PATH veya JAVA_HOME kullanılır. Oyun açıldıktan sonra Java istemcisi çalıştırılmaz.</p>
        <div class="field-actions"><span class="saved-state">Horizon · Minecraft 26.3</span><button class="small-button" id="save-java">KAYDET</button></div>
      </section>
      <section class="settings-card full"><div class="settings-card-head"><div class="card-icon orange">${icon("home", 19)}</div><div><span class="mini-label">OYUN KLASÖRÜ</span><h2>Dosya konumu</h2></div></div><p class="settings-description" id="game-directory">Yükleniyor…</p><div class="directory-note">Oyun dosyaları bu klasörde saklanır. Orijinal Minecraft dosyalarına dokunulmaz.</div></section>
    </div>`;
  document.querySelector("#java-path").value = state?.java_path ?? "";
  document.querySelector("#game-directory").textContent = state?.game_directory ?? "";
  document.querySelector("#save-java").addEventListener("click", saveSettings);
}

function renderVersions() {
  content.innerHTML = `
    <div class="page-heading"><div class="eyebrow"><span class="eyebrow-line"></span> OYUN KÜTÜPHANESİ</div><h1>Sürümler<span class="accent">.</span></h1><p>Mojang sürüm manifestinden doğrulanan oyun sürümleri.</p></div>
    <section class="version-list"><div class="version-row selected"><div class="version-icon">${icon("layers", 19)}</div><div class="version-copy"><strong>Horizon Rust · Minecraft 26.3</strong><span>Yerel Rust oyun istemcisi · Horizon mod sistemi</span></div><span class="release-status">RUST</span><button class="small-button" id="version-play">BAŞLAT</button></div><div class="version-foot">İlk açılışta resmi Minecraft 26.3 dosyaları doğrulanır ve Horizon kaynakları hazırlanır. Fabric Java modları desteklenmez.</div></section>`;
  document.querySelector("#version-play").addEventListener("click", launch);
  updateLaunchButton();
}

async function saveSettings() {
  const javaPath = document.querySelector("#java-path")?.value ?? "";
  try {
    await invoke("save_settings", { javaPath });
    state = await invoke("get_launcher_state");
    toast("Ayarlar kaydedildi.", "success");
    renderSettings();
  } catch (error) {
    toast(String(error), "error");
  }
}

async function launch() {
  if (launchInProgress || gameRunning) return;
  const button = document.querySelector("#launch-button, #version-play");
  const label = document.querySelector("#launch-label");
  launchInProgress = true;
  launchProgressText = "KAYNAKLAR HAZIRLANIYOR";
  if (button) button.disabled = true;
  if (label) label.textContent = launchProgressText;
  try {
    await invoke("launch_game", { version: "26.3" });
  } catch (error) {
    toast(String(error), "error");
  } finally {
    launchInProgress = false;
    launchProgressText = "";
    updateLaunchButton();
  }
}

function updateLaunchButton() {
  const button = document.querySelector("#launch-button, #version-play");
  const label = document.querySelector("#launch-label");
  if (button) button.disabled = launchInProgress || gameRunning;
  if (label) {
    label.textContent = launchInProgress
      ? launchProgressText
      : gameRunning
        ? "OYUN ÇALIŞIYOR"
        : "OYUNU BAŞLAT";
  }
}

function switchView(view) {
  activeView = view;
  document.querySelectorAll(".nav-item[data-view]").forEach((item) => item.classList.toggle("active", item.dataset.view === view));
  document.querySelector("#crumb-view").textContent = { home: "ANA SAYFA", versions: "SÜRÜMLER", settings: "AYARLAR" }[view];
  if (view === "home") renderHome();
  if (view === "settings") renderSettings();
  if (view === "versions") renderVersions();
}

document.querySelectorAll(".nav-item[data-view]").forEach((item) => item.addEventListener("click", () => switchView(item.dataset.view)));
document.querySelector("#minimize").addEventListener("click", async () => {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  getCurrentWindow().minimize();
});
document.querySelector("#close").addEventListener("click", async () => {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  getCurrentWindow().close();
});

listen("install-progress", (event) => {
  if (launchInProgress) {
    launchProgressText = String(event.payload).toLocaleUpperCase("tr");
    const label = document.querySelector("#launch-label");
    if (label) label.textContent = launchProgressText;
  }
});
listen("launcher-error", (event) => toast(String(event.payload), "error"));
listen("game-launched", () => {
  gameRunning = true;
  updateLaunchButton();
  toast(`Horizon Rust ile Minecraft 26.3 açıldı.`, "success");
});
listen("game-exited", () => {
  gameRunning = false;
  updateLaunchButton();
});

try {
  state = await invoke("get_launcher_state");
} catch (error) {
  toast(`Başlatıcı durumu alınamadı: ${error}`, "error");
}
renderHome();
