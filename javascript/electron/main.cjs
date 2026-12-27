// The Windows app: one window that shows the same dist/index.html as the website.
const { app, BrowserWindow, Menu } = require('electron');
const path = require('node:path');

app.disableHardwareAcceleration(); // uses less memory

app.whenReady().then(() => {
  Menu.setApplicationMenu(null);
  const window = new BrowserWindow({ width: 1500, height: 950, autoHideMenuBar: true, title: 'Map Art Generator (JavaScript)' });
  window.on('page-title-updated', (e) => e.preventDefault()); // keep the title above
  // The app never leaves its own page or opens others.
  window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  window.webContents.on('will-navigate', (e) => e.preventDefault());
  window.loadFile(path.join(__dirname, '../dist/index.html'));
});
app.on('window-all-closed', () => app.quit());
