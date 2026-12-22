// File actions of the media cards (Open / Save / Share). In the Android app the WebView cannot
// download (no <a download>, no blob: downloads, no navigator.share with files), so the bytes go to
// the app's `HarnessFiles` bridge in base64 chunks and the app saves them to Downloads, opens them
// with an installed app, or shares them. In a browser the usual download / share paths are used.

const SLICE_BYTES = 6 * 1024 * 1024;
const CHUNK_BYTES = 384 * 1024;

let api = null;

export function initFileActions(viewApi) {
  api = viewApi;
}

/** The Android bridge, or null in a normal browser. */
function nativeFiles() {
  const bridge = window.HarnessFiles;
  return bridge && typeof bridge.begin === 'function' ? bridge : null;
}

function errText(err) {
  return err && err.message ? err.message : 'error';
}

/** Types a blob: URL may carry; it is same-origin, so HTML or SVG from a desktop must never open as a page. */
const SAFE_MIME = /^(image\/(png|jpeg|gif|webp|avif|bmp)|video\/[\w.+-]+|audio\/[\w.+-]+|application\/pdf)$/;

// 安全修复：blob: 页面与客户端同源，桌面给出的 text/html 或 image/svg+xml 会在这里执行脚本。
function safeType(mime) {
  const type = String(mime || '').split(';')[0].trim().toLowerCase();
  return SAFE_MIME.test(type) ? type : 'application/octet-stream';
}

export async function fetchFileBlob(path, stat) {
  const url = '/api/v1/file?path=' + encodeURIComponent(path);
  const size = Number(stat && stat.size) || 0;
  if (!api.relayActive || size <= SLICE_BYTES) {
    const res = await api.apiFetch(url, { credentials: 'same-origin' });
    if (!res.ok) throw new Error('HTTP ' + res.status);
    const blob = await res.blob();
    return new Blob([blob], { type: safeType(blob.type) });
  }
  const parts = [];
  let offset = 0;
  while (offset < size) {
    const end = Math.min(size - 1, offset + SLICE_BYTES - 1);
    const res = await api.apiFetch(url, {
      credentials: 'same-origin',
      headers: { range: 'bytes=' + offset + '-' + end },
    });
    if (!res.ok && res.status !== 206) throw new Error('HTTP ' + res.status);
    const buf = await res.arrayBuffer();
    if (!buf.byteLength) break;
    parts.push(buf);
    offset += buf.byteLength;
  }
  return new Blob(parts, { type: safeType(stat && stat.mime) });
}

function toBase64(bytes) {
  let bin = '';
  for (let i = 0; i < bytes.length; i += 0x8000) {
    bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  }
  return btoa(bin);
}

/** Streams the file to the app and runs `action` ('open' | 'save' | 'share') on it. */
async function viaApp(bridge, item, action) {
  const name = item.stat.name || 'file';
  api.toast('Downloading ' + name + '…');
  const blob = await fetchFileBlob(item.path, item.stat);
  const id = bridge.begin(name, String(item.stat.mime || blob.type || ''));
  if (!id) throw new Error('cannot create file');
  try {
    for (let offset = 0; offset < blob.size; offset += CHUNK_BYTES) {
      const buf = await blob.slice(offset, offset + CHUNK_BYTES).arrayBuffer();
      if (!bridge.append(id, toBase64(new Uint8Array(buf)))) throw new Error('write failed');
    }
  } catch (err) {
    bridge.abort(id);
    throw err;
  }
  const result = String(bridge.finish(id, action) || '');
  if (result.startsWith('error:')) throw new Error(result.slice(6).trim());
  if (result) api.toast(result);
}

export async function saveFile(item) {
  try {
    const bridge = nativeFiles();
    if (bridge) {
      await viaApp(bridge, item, 'save');
      return;
    }
    const a = document.createElement('a');
    let obj = '';
    if (!api.relayActive) {
      a.href = '/api/v1/file?path=' + encodeURIComponent(item.path) + '&download=1';
    } else {
      obj = URL.createObjectURL(await fetchFileBlob(item.path, item.stat));
      a.href = obj;
    }
    a.download = item.stat.name || 'file';
    document.body.appendChild(a);
    a.click();
    a.remove();
    if (obj) setTimeout(() => URL.revokeObjectURL(obj), 5000);
    api.toast('Saved ' + (item.stat.name || 'file'));
  } catch (err) {
    api.toast('Save failed: ' + errText(err));
  }
}

export async function openFile(item) {
  try {
    const bridge = nativeFiles();
    if (bridge) {
      await viaApp(bridge, item, 'open');
      return;
    }
    const url = api.relayActive
      ? URL.createObjectURL(await fetchFileBlob(item.path, item.stat))
      : '/api/v1/file?path=' + encodeURIComponent(item.path);
    if (!window.open(url, '_blank')) await saveFile(item);
  } catch (err) {
    api.toast('Open failed: ' + errText(err));
  }
}

export async function shareFile(item) {
  const bridge = nativeFiles();
  if (bridge) {
    try {
      await viaApp(bridge, item, 'share');
    } catch (err) {
      api.toast('Share failed: ' + errText(err));
    }
    return;
  }
  try {
    const blob = await fetchFileBlob(item.path, item.stat);
    const file = new File([blob], item.stat.name || 'file', { type: item.stat.mime || 'application/octet-stream' });
    if (navigator.share && navigator.canShare && navigator.canShare({ files: [file] })) {
      await navigator.share({ files: [file], title: file.name });
      return;
    }
    if (navigator.share) {
      await navigator.share({ title: file.name, text: item.path });
      return;
    }
  } catch (err) {
    if (err && err.name === 'AbortError') return;
  }
  await saveFile(item);
}
