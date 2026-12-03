// Toolbar button: focus an open app tab, or open a new one.
// No permissions needed: runtime.getContexts (Chrome 116+) lists this
// extension's own pages, and tabs.create/update and windows.update work
// without the "tabs" permission.
const APP_URL = chrome.runtime.getURL('app/index.html');

async function openApp() {
  const contexts = await chrome.runtime.getContexts({
    contextTypes: ['TAB'],
    documentUrls: [APP_URL],
  });
  const existing = contexts.find(context => context.tabId >= 0);
  if (existing) {
    const tab = await chrome.tabs.update(existing.tabId, { active: true });
    if (tab && tab.windowId >= 0) await chrome.windows.update(tab.windowId, { focused: true });
    return existing.tabId;
  }
  const tab = await chrome.tabs.create({ url: APP_URL });
  return tab.id;
}

chrome.action.onClicked.addListener(() => {
  openApp().catch(error => console.error('leafcanvas: 앱 탭을 열지 못했습니다.', error));
});

// Exposed for the local test driver only.
globalThis.openApp = openApp;
