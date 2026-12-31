import React, { useEffect, useState } from 'react';
import { Button, Dialog, Space, Tag } from 'tdesign-react';
import { FullscreenExitIcon, FullscreenIcon, MinusIcon } from 'tdesign-icons-react';
import '@xterm/xterm/css/xterm.css';
import { useI18n } from 'i18n';
import {
  closeTerminal,
  minimizeActiveTerminal,
  minimizeTerminal,
  mountTerminal,
  TerminalStatus,
  useTerminalState,
} from './terminalStore';

/** 全屏时弹窗铺满视口：高度为整个视口，去掉圆角与外边距。 */
const FULLSCREEN_DIALOG_STYLE: React.CSSProperties = {
  height: '100vh',
  maxWidth: 'none',
  margin: 0,
  borderRadius: 0,
};

/** 各阶段在标题标签中使用的颜色。 */
const STATUS_THEMES: Record<TerminalStatus, 'warning' | 'success' | 'danger'> = {
  connecting: 'warning',
  connected: 'success',
  closed: 'danger',
};

/**
 * 终端弹窗：显示当前会话（来自终端仓库），正文是 xterm.js 终端。
 *
 * - 最小化：隐藏弹窗，会话保持连接，可在会话列表中恢复；
 * - 关闭（X）：结束会话，服务端随之结束远程会话或本机 shell；
 * - 页面卸载（例如切换到其他菜单）时，当前会话自动转入后台，等同于最小化。
 *
 * 弹窗本身不持有连接，所以关闭弹窗、切换页面都不会断开会话。
 */
export default function TerminalDialog() {
  const { t } = useI18n();
  const { sessions, activeKey } = useTerminalState();
  const session = sessions.find((item) => item.key === activeKey);
  const visible = Boolean(session && !session.minimized);
  // 只有弹窗可见时才把终端挂载进正文，否则终端保留在仓库中。
  const shownKey = visible ? session?.key : undefined;
  const [container, setContainer] = useState<HTMLDivElement | null>(null);
  const [fullscreen, setFullscreen] = useState(false);

  // 弹窗隐藏后退出全屏，下次打开恢复普通尺寸。
  useEffect(() => {
    if (!visible) {
      setFullscreen(false);
    }
  }, [visible]);

  // 挂载或切换会话时把终端移入正文；卸载或隐藏时移出（会话本身仍然保留）。
  useEffect(() => {
    if (!shownKey || !container) {
      return undefined;
    }
    return mountTerminal(shownKey, container);
  }, [shownKey, container]);

  // 页面卸载时，弹窗中的会话转入后台，不随页面一起断开。
  useEffect(() => () => minimizeActiveTerminal(), []);

  const status: TerminalStatus = session?.status ?? 'connecting';
  const statusLabel = {
    connecting: t('连接中…'),
    connected: t('已连接'),
    closed: t('已断开'),
  }[status];

  return (
    <Dialog
      header={
        <Space size={8} align='center'>
          <span>{session?.connection.name ?? t('Web 终端')}</span>
          <Tag theme={STATUS_THEMES[status]} variant='light'>
            {statusLabel}
          </Tag>
          {status === 'closed' && session?.statusText && (
            <span style={{ fontSize: 12, color: 'var(--td-text-color-secondary)' }}>{session.statusText}</span>
          )}
          <Button
            variant='text'
            shape='square'
            title={t('最小化')}
            icon={<MinusIcon />}
            onClick={() => session && minimizeTerminal(session.key)}
          />
          <Button
            variant='text'
            shape='square'
            title={fullscreen ? t('退出全屏') : t('全屏')}
            icon={fullscreen ? <FullscreenExitIcon /> : <FullscreenIcon />}
            onClick={() => setFullscreen((value) => !value)}
          />
        </Space>
      }
      visible={visible}
      placement='center'
      // 本版本 TDesign 没有全屏模式，全屏通过铺满视口实现。
      // 默认顶距至少 48px，会让弹窗偏上；这里用视口比例让上下边距接近，全屏时顶部归零。
      top={fullscreen ? 0 : '4vh'}
      width={fullscreen ? '100vw' : '94%'}
      style={fullscreen ? FULLSCREEN_DIALOG_STYLE : undefined}
      footer={false}
      destroyOnClose
      closeOnOverlayClick={false}
      onClose={() => session && closeTerminal(session.key)}
      onCancel={() => session && closeTerminal(session.key)}
    >
      <div
        ref={setContainer}
        style={{
          // 全屏时占满视口，减去弹窗头部与内边距；普通模式下保持弹窗居中且留有边距。
          height: fullscreen ? 'calc(100vh - 100px)' : 'calc(90vh - 130px)',
          minHeight: 320,
          borderRadius: 'var(--td-radius-medium)',
          overflow: 'hidden',
        }}
      />
    </Dialog>
  );
}
