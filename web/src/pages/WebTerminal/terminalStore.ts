import { useSyncExternalStore } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { buildWebTerminalWsUrl, WebTerminalConnection } from 'services/webterminal';
import { getToken } from 'utils/auth';
import { useI18n } from 'i18n';

/**
 * 浏览器端的终端会话仓库。
 *
 * 会话（WebSocket 与 xterm.js 实例）保存在这里，而不是保存在弹窗组件里：
 * - 最小化弹窗只是隐藏界面，会话保持连接；
 * - 切换页面（连接列表 / 会话列表）也不会断开会话；
 * - 同一连接只保留一个会话，再次点击“连接”时复用它，而不是新建。
 *
 * 只有在关闭（点击弹窗的关闭按钮、在会话列表中关闭、会话被服务端结束）时才会释放资源。
 */

/** 终端连接的阶段：连接中、已连接、已结束。 */
export type TerminalStatus = 'connecting' | 'connected' | 'closed';

/** 翻译函数，与 `useI18n().t` 相同，用于终端里打印的提示文字。 */
export type Translate = ReturnType<typeof useI18n>['t'];

/** 一个浏览器端终端会话的可展示信息，属于不可变状态快照的一部分。 */
export interface TerminalSession {
  /** 本地会话 id，仅在浏览器内有效。 */
  key: string;
  /** 所属连接（打开时的快照）。 */
  connection: WebTerminalConnection;
  /** 打开时间（Unix 秒）。 */
  startedAt: number;
  /** 当前阶段。 */
  status: TerminalStatus;
  /** 结束时的原因。 */
  statusText: string;
  /** 是否已最小化（隐藏弹窗但保持会话）。 */
  minimized: boolean;
}

/** 仓库的状态快照。每次变化都会生成新对象，便于 React 比较。 */
export interface TerminalState {
  /** 全部本地会话。 */
  sessions: TerminalSession[];
  /** 当前在弹窗中显示（或最近显示）的会话。 */
  activeKey: string | undefined;
}

/** 会话持有的资源，不进入状态快照。 */
interface Runtime {
  /** xterm 挂载的容器元素，弹窗显示时被移入弹窗正文。 */
  element: HTMLDivElement;
  /** xterm 实例。 */
  term: Terminal;
  /** 自适应尺寸插件。 */
  fit: FitAddon;
  /** 与服务端的 WebSocket。 */
  ws: WebSocket;
  /** xterm 是否已经 open 到元素上（需要元素在页面中时才能 open）。 */
  opened: boolean;
  /** 容器尺寸变化时重新计算行列数。 */
  observer: ResizeObserver;
  /** 需要在释放时取消的订阅。 */
  subscriptions: Array<{ dispose: () => void }>;
}

let state: TerminalState = { sessions: [], activeKey: undefined };
const runtimes = new Map<string, Runtime>();
const listeners = new Set<() => void>();
let counter = 0;

/** 订阅状态变化，供 `useSyncExternalStore` 使用。 */
function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** 读取当前状态快照。 */
function getSnapshot(): TerminalState {
  return state;
}

/** 更新状态并通知订阅者。 */
function update(next: (current: TerminalState) => TerminalState) {
  state = next(state);
  listeners.forEach((listener) => listener());
}

/** 在组件中读取终端仓库状态。 */
export function useTerminalState(): TerminalState {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

/** 按 key 修改一个会话，其余会话保持不变。 */
function patchSession(key: string, patch: Partial<TerminalSession>) {
  update((current) => ({
    ...current,
    sessions: current.sessions.map((session) => (session.key === key ? { ...session, ...patch } : session)),
  }));
}

/** 服务端在 WebSocket 文本帧中发送的状态消息。 */
interface StatusMessage {
  type: 'status';
  status: 'connected' | 'closed';
  message?: string | null;
}

/** 解析文本帧，只接受 `status` 消息；格式不对时返回 undefined。 */
function parseStatus(text: string): StatusMessage | undefined {
  try {
    const parsed = JSON.parse(text) as Partial<StatusMessage>;
    return parsed.type === 'status' && (parsed.status === 'connected' || parsed.status === 'closed')
      ? (parsed as StatusMessage)
      : undefined;
  } catch {
    return undefined;
  }
}

/** 恢复显示一个会话（取消最小化，并设为当前会话）。 */
export function restoreTerminal(key: string): void {
  if (!state.sessions.some((session) => session.key === key)) {
    return;
  }
  update((current) => ({
    ...current,
    activeKey: key,
    sessions: current.sessions.map((session) => (session.key === key ? { ...session, minimized: false } : session)),
  }));
}

/** 最小化一个会话：隐藏弹窗，会话保持连接。 */
export function minimizeTerminal(key: string): void {
  patchSession(key, { minimized: true });
}

/** 最小化当前显示的会话。页面卸载（例如切换到其他页面）时调用，弹窗随页面消失，会话转入后台。 */
export function minimizeActiveTerminal(): void {
  const active = state.sessions.find((session) => session.key === state.activeKey);
  if (active && !active.minimized) {
    minimizeTerminal(active.key);
  }
}

/** 关闭会话：断开 WebSocket，服务端随之结束远程会话或本机 shell，并释放浏览器端资源。 */
export function closeTerminal(key: string): void {
  const runtime = runtimes.get(key);
  if (runtime) {
    runtimes.delete(key);
    runtime.observer.disconnect();
    runtime.subscriptions.forEach((subscription) => subscription.dispose());
    runtime.ws.onclose = null;
    runtime.ws.close();
    runtime.term.dispose();
    runtime.element.remove();
  }
  update((current) => ({
    sessions: current.sessions.filter((session) => session.key !== key),
    activeKey: current.activeKey === key ? undefined : current.activeKey,
  }));
}

/**
 * 创建会话的资源并建立 WebSocket。
 *
 * 协议要点（与服务端 `api/webterminal.rs` 对应）：
 * - 连接建立后首条文本帧发送 `open`，携带令牌与初始尺寸；令牌不放在 URL 中，避免被访问日志记录；
 * - 键盘输入以二进制帧发送，终端输出以二进制帧接收；
 * - 窗口尺寸变化以文本帧 `resize` 发送；
 * - 服务端的 `status` 文本帧通知已连接或已结束。
 */
function createRuntime(key: string, connection: WebTerminalConnection, t: Translate): Runtime {
  const element = document.createElement('div');
  element.style.cssText =
    'width:100%;height:100%;box-sizing:border-box;padding:8px;background:#1e1e1e;overflow:hidden;';

  const term = new Terminal({
    cursorBlink: true,
    fontSize: 14,
    fontFamily: 'Menlo, Monaco, Consolas, "Liberation Mono", "Courier New", monospace',
    scrollback: 5000,
    theme: { background: '#1e1e1e', foreground: '#d4d4d4', cursor: '#d4d4d4' },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);

  const ws = new WebSocket(buildWebTerminalWsUrl());
  ws.binaryType = 'arraybuffer';
  const encoder = new TextEncoder();
  // 只有收到 connected 之后才允许发送输入与尺寸，否则服务端会把它们当作非法的首条消息。
  let connected = false;
  let finished = false;

  /**
   * 结束会话：只处理一次。
   * 弹窗可见时保留会话并显示原因；不可见（已最小化或已切换）时直接释放，因为用户无法看到它。
   */
  const finish = (message: string) => {
    if (finished) {
      return;
    }
    finished = true;
    connected = false;
    const session = state.sessions.find((item) => item.key === key);
    if (!session) {
      return;
    }
    const visible = state.activeKey === key && !session.minimized;
    if (!visible) {
      closeTerminal(key);
      return;
    }
    patchSession(key, { status: 'closed', statusText: message });
    term.write(`\r\n\x1b[33m[${message}]\x1b[0m\r\n`);
  };

  ws.onopen = () => {
    ws.send(
      JSON.stringify({
        type: 'open',
        token: getToken(),
        connection_id: connection.id,
        cols: term.cols,
        rows: term.rows,
      }),
    );
  };

  ws.onmessage = (event: MessageEvent) => {
    if (typeof event.data === 'string') {
      const message = parseStatus(event.data);
      if (!message) {
        return;
      }
      if (message.status === 'connected') {
        connected = true;
        patchSession(key, { status: 'connected', statusText: '' });
        if (element.isConnected) {
          term.focus();
        }
      } else {
        finish(message.message || t('连接已关闭'));
      }
      return;
    }
    term.write(new Uint8Array(event.data as ArrayBuffer));
  };

  ws.onerror = () => finish(t('无法连接到终端服务'));
  ws.onclose = () => finish(t('连接已关闭'));

  const dataSubscription = term.onData((data) => {
    if (connected && ws.readyState === WebSocket.OPEN) {
      ws.send(encoder.encode(data));
    }
  });
  const resizeSubscription = term.onResize(({ cols, rows }) => {
    if (connected && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: 'resize', cols, rows }));
    }
  });

  // 容器尺寸变化（弹窗显示、缩放、全屏）时重新计算行列数，行列变化会通过 onResize 通知服务端。
  // 元素被移出页面时尺寸为 0，此时不调整，避免把终端缩成 0 行列。
  const observer = new ResizeObserver(() => {
    if (element.isConnected && element.clientWidth > 0 && element.clientHeight > 0) {
      fit.fit();
    }
  });
  observer.observe(element);

  return {
    element,
    term,
    fit,
    ws,
    opened: false,
    observer,
    subscriptions: [dataSubscription, resizeSubscription],
  };
}

/**
 * 打开连接的终端。同一连接已有会话时复用它（恢复显示），否则新建一个会话。
 * 已结束的旧会话不复用，直接替换。
 */
export function openTerminal(connection: WebTerminalConnection, t: Translate): void {
  const existing = state.sessions.find((session) => session.connection.id === connection.id);
  if (existing && existing.status !== 'closed') {
    restoreTerminal(existing.key);
    return;
  }
  if (existing) {
    closeTerminal(existing.key);
  }

  counter += 1;
  const key = `local-${Date.now()}-${counter}`;
  runtimes.set(key, createRuntime(key, connection, t));
  const session: TerminalSession = {
    key,
    connection,
    startedAt: Math.floor(Date.now() / 1000),
    status: 'connecting',
    statusText: '',
    minimized: false,
  };
  update((current) => ({ sessions: [...current.sessions, session], activeKey: key }));
}

/** 查找某个连接在本浏览器中的会话，用于会话列表把后端会话与本地会话对应起来。 */
export function findTerminalByConnection(connectionId: string): TerminalSession | undefined {
  return state.sessions.find((session) => session.connection.id === connectionId);
}

/**
 * 把会话的 xterm 挂载到容器中，返回取消挂载的函数。
 * 第一次挂载时才调用 xterm 的 open（需要元素在页面中才能正确测量）；之后只是移动元素。
 */
export function mountTerminal(key: string, container: HTMLElement): () => void {
  const runtime = runtimes.get(key);
  if (!runtime) {
    return () => undefined;
  }
  container.appendChild(runtime.element);
  if (!runtime.opened) {
    runtime.term.open(runtime.element);
    runtime.opened = true;
  }
  runtime.fit.fit();
  return () => {
    if (runtime.element.parentNode === container) {
      container.removeChild(runtime.element);
    }
  };
}
