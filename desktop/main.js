/**
 * KilatDM — shell desktop Electron.
 *
 * Dev   : membuka http://localhost:3000 (server Next.js dijalankan manual).
 * Prod  : menjalankan server Next.js standalone yang dibundel di
 *         resources/app-server menggunakan binary Electron sendiri
 *         (ELECTRON_RUN_AS_NODE), lalu membukanya di BrowserWindow.
 */
const { app, BrowserWindow, shell, session, Menu } = require('electron');
const { spawn } = require('child_process');
const path = require('path');
const http = require('http');

const PORT = 31773;
const URL_APP = `http://127.0.0.1:${PORT}`;
let serverProc = null;
let mainWindow = null;

function startBundledServer() {
  const serverDir = path.join(process.resourcesPath, 'app-server');
  serverProc = spawn(process.execPath, [path.join(serverDir, 'server.js')], {
    cwd: serverDir,
    env: {
      ...process.env,
      ELECTRON_RUN_AS_NODE: '1',
      NODE_ENV: 'production',
      PORT: String(PORT),
      HOSTNAME: '127.0.0.1',
      // data (riwayat unduhan & file) di folder data aplikasi, bukan folder instalasi
      KILAT_DATA_DIR: app.getPath('userData'),
    },
    windowsHide: true,
  });
  serverProc.on('error', (e) => console.error('[server]', e));
}

function waitForServer(timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  return new Promise((resolve, reject) => {
    const ping = () => {
      const req = http.get(`${URL_APP}/api/tasks`, (res) => {
        res.resume();
        resolve();
      });
      req.on('error', () => {
        if (Date.now() > deadline) reject(new Error('Server tidak merespons'));
        else setTimeout(ping, 500);
      });
    };
    ping();
  });
}

function createWindow() {
  mainWindow = new BrowserWindow({
    width: 1280,
    height: 860,
    minWidth: 940,
    minHeight: 600,
    backgroundColor: '#0a0e17',
    title: 'KilatDM — Download Manager',
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
    },
  });

  // tautan unduhan file (tombol Simpan) -> dialog simpan Windows
  session.defaultSession.on('will-download', (_event, item) => {
    item.setSaveDialogOptions({ defaultPath: item.getFilename() });
  });

  // buka tautan eksternal di browser bawaan
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    shell.openExternal(url);
    return { action: 'deny' };
  });

  mainWindow.loadURL(URL_APP);
}

const template = [
  {
    label: 'KilatDM',
    submenu: [
      { role: 'about', label: 'Tentang KilatDM' },
      { type: 'separator' },
      { role: 'quit', label: 'Keluar' },
    ],
  },
];

app.whenReady().then(async () => {
  Menu.setApplicationMenu(Menu.buildFromTemplate(template));
  if (!app.isPackaged) {
    // mode dev: server Next.js dijalankan terpisah
    try {
      await waitForServer(15000);
    } catch {
      /* biarkan tetap mencoba memuat */
    }
    createWindow();
  } else {
    startBundledServer();
    try {
      await waitForServer();
    } catch (e) {
      console.error(e);
    }
    createWindow();
  }

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});

app.on('window-all-closed', () => {
  if (serverProc) serverProc.kill();
  app.quit();
});
