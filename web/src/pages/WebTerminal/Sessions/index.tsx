import React, { memo, useCallback, useEffect, useMemo, useState } from 'react';
import { Alert, Button, Card, MessagePlugin, Popconfirm, Space, Table, Tag } from 'tdesign-react';
import { RefreshIcon } from 'tdesign-icons-react';
import {
  closeWebTerminalSession,
  listWebTerminalSessions,
  WebTerminalKind,
  WebTerminalSession,
} from 'services/webterminal';
import { useI18n } from 'i18n';
import { closeTerminal, restoreTerminal, TerminalSession, useTerminalState } from '../terminalStore';
import TerminalDialog from '../TerminalDialog';

/** 会话列表的自动刷新间隔（毫秒）。 */
const REFRESH_INTERVAL = 5000;
/** 关闭本地会话后，等待服务端结束会话再刷新列表的时间（毫秒）。 */
const REFRESH_AFTER_CLOSE = 300;

/** 连接类型对应的中文标签。 */
const KIND_LABELS: Record<WebTerminalKind, string> = {
  local: '本机终端',
  ssh: 'SSH',
  telnet: 'Telnet',
};

/** 列表中的一行：服务端会话与本浏览器中的会话合并后的结果。 */
interface SessionRow {
  /** 行的唯一标识。 */
  rowKey: string;
  /** 连接名称。 */
  connectionName: string;
  /** 连接类型。 */
  kind: WebTerminalKind;
  /** 开始时间（Unix 秒）。 */
  startedAt: number;
  /** 服务端会话 id；仅服务端有记录时存在。 */
  remoteId?: string;
  /** 本浏览器中对应的会话；其他窗口打开的会话没有。 */
  local?: TerminalSession;
}

/**
 * Web 终端会话列表页。
 *
 * 列表合并两类会话：
 * - 服务端正在进行的会话（所有浏览器打开的都有）；
 * - 本浏览器中的会话，包括已最小化的。
 *
 * 本浏览器的会话可以“恢复”回弹窗，也可以“关闭”；其他窗口打开的会话只能由管理员关闭。
 */
export default memo(() => {
  const { t } = useI18n();
  const { sessions: localSessions } = useTerminalState();
  const [remoteSessions, setRemoteSessions] = useState<WebTerminalSession[]>([]);
  const [loading, setLoading] = useState(false);

  /** 读取服务端会话列表。自动刷新时不打扰用户：失败只在手动刷新时提示。 */
  const reload = useCallback(
    async (silent: boolean) => {
      if (!silent) {
        setLoading(true);
      }
      try {
        setRemoteSessions(await listWebTerminalSessions());
      } catch (err) {
        if (!silent) {
          MessagePlugin.error(err instanceof Error ? err.message : t('读取会话列表失败'));
        }
      } finally {
        if (!silent) {
          setLoading(false);
        }
      }
    },
    [t],
  );

  useEffect(() => {
    reload(false);
    const timer = window.setInterval(() => reload(true), REFRESH_INTERVAL);
    return () => window.clearInterval(timer);
  }, [reload]);

  const rows = useMemo<SessionRow[]>(() => {
    const remoteRows: SessionRow[] = remoteSessions.map((item) => ({
      rowKey: item.id,
      connectionName: item.connectionName,
      kind: item.kind,
      startedAt: item.startedAt,
      remoteId: item.id,
      local: localSessions.find((session) => session.connection.id === item.connectionId),
    }));
    // 本地已经打开、但服务端还没有登记的会话（例如仍在连接中），也要显示出来。
    const localOnlyRows: SessionRow[] = localSessions
      .filter((session) => !remoteSessions.some((item) => item.connectionId === session.connection.id))
      .map((session) => ({
        rowKey: session.key,
        connectionName: session.connection.name,
        kind: session.connection.kind,
        startedAt: session.startedAt,
        local: session,
      }));
    return [...remoteRows, ...localOnlyRows];
  }, [remoteSessions, localSessions]);

  /** 恢复：把会话重新显示为弹窗。 */
  const handleRestore = (row: SessionRow) => {
    if (row.local) {
      restoreTerminal(row.local.key);
    }
  };

  /** 关闭：本地会话断开 WebSocket（服务端随之结束会话）；其他窗口的会话由服务端强制关闭。 */
  const handleClose = async (row: SessionRow) => {
    try {
      if (row.local) {
        closeTerminal(row.local.key);
      } else if (row.remoteId) {
        await closeWebTerminalSession(row.remoteId);
      }
      MessagePlugin.success(t('会话已关闭'));
      window.setTimeout(() => reload(true), REFRESH_AFTER_CLOSE);
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('关闭失败'));
    }
  };

  /** 会话状态标签：本浏览器中的会话区分连接中、已最小化与显示中。 */
  const statusOf = (
    row: SessionRow,
  ): { label: string; theme: 'default' | 'warning' | 'primary' | 'success' | 'danger' } => {
    if (!row.local) {
      return { label: t('其他窗口'), theme: 'default' };
    }
    if (row.local.status === 'connecting') {
      return { label: t('连接中…'), theme: 'warning' };
    }
    if (row.local.status === 'closed') {
      return { label: t('已断开'), theme: 'danger' };
    }
    return row.local.minimized ? { label: t('已最小化'), theme: 'primary' } : { label: t('显示中'), theme: 'success' };
  };

  return (
    <Card
      bordered
      title={t('会话列表')}
      actions={
        <Button variant='outline' icon={<RefreshIcon />} onClick={() => reload(false)}>
          {t('刷新')}
        </Button>
      }
    >
      <Alert
        theme='info'
        message={t(
          '这里显示正在进行的终端会话。在终端弹窗中点击「最小化」，会话会保持连接并转入这里；可以随时在这里恢复或关闭。关闭终端弹窗（X）会直接结束会话。',
        )}
        style={{ marginBottom: 16 }}
      />
      <Table
        rowKey='rowKey'
        size='small'
        loading={loading}
        data={rows}
        empty={t('当前没有进行中的终端会话')}
        columns={[
          {
            colKey: 'connectionName',
            title: t('连接名称'),
            ellipsis: true,
          },
          {
            colKey: 'kind',
            title: t('类型'),
            width: 100,
            cell: ({ row }) => <Tag variant='light'>{t(KIND_LABELS[(row as SessionRow).kind])}</Tag>,
          },
          {
            colKey: 'status',
            title: t('状态'),
            width: 100,
            cell: ({ row }) => {
              const { label, theme } = statusOf(row as SessionRow);
              return (
                <Tag theme={theme} variant='light'>
                  {label}
                </Tag>
              );
            },
          },
          {
            colKey: 'startedAt',
            title: t('开始时间'),
            width: 180,
            cell: ({ row }) => <span>{new Date((row as SessionRow).startedAt * 1000).toLocaleString()}</span>,
          },
          {
            colKey: 'operation',
            title: t('操作'),
            // 只放文字按钮，列宽随内容收缩，避免在常见宽度下需要横向滑动。
            width: 128,
            cell: ({ row }) => {
              const session = row as SessionRow;
              return (
                <Space size={0}>
                  {session.local && (
                    <Button variant='text' theme='primary' size='small' onClick={() => handleRestore(session)}>
                      {t('恢复')}
                    </Button>
                  )}
                  <Popconfirm content={t('确认关闭该会话？')} onConfirm={() => handleClose(session)}>
                    <Button variant='text' theme='danger' size='small'>
                      {t('关闭')}
                    </Button>
                  </Popconfirm>
                </Space>
              );
            },
          },
        ]}
      />
      {/* 恢复会话时在本页显示弹窗；弹窗本身不持有连接，关闭弹窗不会断开会话。 */}
      <TerminalDialog />
    </Card>
  );
});
