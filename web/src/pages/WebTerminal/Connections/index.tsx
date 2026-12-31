import React, { memo, useCallback, useEffect, useState } from 'react';
import { Button, Card, Dialog, MessagePlugin, Popconfirm, Space, Table, Tag } from 'tdesign-react';
import { AddIcon, RefreshIcon } from 'tdesign-icons-react';
import {
  checkSavedWebTerminalConnection,
  deleteWebTerminalConnection,
  listWebTerminalConnections,
  WebTerminalCheckReport,
  WebTerminalConnection,
  WebTerminalKind,
} from 'services/webterminal';
import { useI18n } from 'i18n';
import ConnectionForm from './ConnectionForm';
import CheckResult from './CheckResult';
import TerminalDialog from '../TerminalDialog';
import { openTerminal } from '../terminalStore';

/** 连接类型对应的中文标签，展示时再经过翻译。 */
const KIND_LABELS: Record<WebTerminalKind, string> = {
  local: '本机终端',
  ssh: 'SSH',
  telnet: 'Telnet',
};

/** 连接类型对应的标签颜色。 */
const KIND_THEMES: Record<WebTerminalKind, 'primary' | 'success' | 'warning'> = {
  local: 'success',
  ssh: 'primary',
  telnet: 'warning',
};

/**
 * Web 终端连接列表页：管理本机终端、SSH 与 Telnet 连接，并可直接在弹窗中打开终端。
 * 密码与私钥只在保存时提交，列表中只显示连接的基本信息。
 */
export default memo(() => {
  const { t } = useI18n();
  const [connections, setConnections] = useState<WebTerminalConnection[]>([]);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [formVisible, setFormVisible] = useState(false);
  const [editing, setEditing] = useState<WebTerminalConnection | undefined>(undefined);
  const [formKey, setFormKey] = useState(0);
  const [checkingId, setCheckingId] = useState<string | undefined>(undefined);
  const [checkResult, setCheckResult] = useState<{ name: string; report: WebTerminalCheckReport } | undefined>(
    undefined,
  );

  /** 重新读取连接列表。 */
  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const res = await listWebTerminalConnections();
      setConnections(res.connections);
      setWarnings(res.warnings);
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('读取连接列表失败'));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    reload();
  }, [reload]);

  const openCreate = () => {
    setEditing(undefined);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const openEdit = (connection: WebTerminalConnection) => {
    setEditing(connection);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  /** 检查已保存的连接（使用其保存的测试命令），结果显示在弹窗中。 */
  const handleCheck = async (connection: WebTerminalConnection) => {
    setCheckingId(connection.id);
    try {
      const report = await checkSavedWebTerminalConnection(connection.id);
      setCheckResult({ name: connection.name, report });
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('检查失败'));
    } finally {
      setCheckingId(undefined);
    }
  };

  /** 删除连接，成功后刷新列表。 */
  const handleDelete = async (connection: WebTerminalConnection) => {
    try {
      await deleteWebTerminalConnection(connection.id);
      MessagePlugin.success(t('连接已删除'));
      await reload();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('删除失败'));
    }
  };

  /** 连接的地址文本：本机终端显示固定文案，SSH 显示 用户@主机:端口，Telnet 显示 主机:端口。 */
  const addressOf = (connection: WebTerminalConnection): string => {
    if (connection.kind === 'local') {
      return t('本机');
    }
    const hostPort = `${connection.host}:${connection.port}`;
    return connection.kind === 'ssh' ? `${connection.username}@${hostPort}` : hostPort;
  };

  return (
    <>
      {warnings.map((text) => (
        <Tag key={text} theme='warning' variant='light' style={{ marginBottom: 8, whiteSpace: 'normal' }}>
          {text}
        </Tag>
      ))}
      <Card
        bordered
        title={t('连接列表')}
        actions={
          <Space>
            <Button variant='outline' icon={<RefreshIcon />} onClick={() => reload()}>
              {t('刷新')}
            </Button>
            <Button icon={<AddIcon />} theme='primary' onClick={openCreate}>
              {t('添加连接')}
            </Button>
          </Space>
        }
      >
        <Table
          rowKey='id'
          size='small'
          loading={loading}
          data={connections}
          empty={t('暂无连接，点击「添加连接」开始配置')}
          columns={[
            {
              colKey: 'name',
              title: t('名称'),
              ellipsis: true,
            },
            {
              colKey: 'kind',
              title: t('类型'),
              width: 120,
              cell: ({ row }) => (
                <Tag theme={KIND_THEMES[row.kind as WebTerminalKind]} variant='light'>
                  {t(KIND_LABELS[row.kind as WebTerminalKind])}
                </Tag>
              ),
            },
            {
              colKey: 'address',
              title: t('地址'),
              ellipsis: true,
              cell: ({ row }) => <span>{addressOf(row as WebTerminalConnection)}</span>,
            },
            {
              colKey: 'auth',
              title: t('认证'),
              width: 120,
              cell: ({ row }) => {
                const connection = row as WebTerminalConnection;
                if (connection.kind !== 'ssh') {
                  return <span style={{ color: 'var(--td-text-color-placeholder)' }}>-</span>;
                }
                return <Tag variant='outline'>{connection.authMethod === 'private_key' ? t('私钥') : t('密码')}</Tag>;
              },
            },
            {
              colKey: 'operation',
              title: t('操作'),
              // 操作按钮只放文字，列宽随内容收缩，保证四个按钮在常见宽度下无需横向滚动。
              width: 232,
              cell: ({ row }) => {
                const connection = row as WebTerminalConnection;
                return (
                  <Space size={0} breakLine={false}>
                    <Button variant='text' theme='primary' size='small' onClick={() => openTerminal(connection, t)}>
                      {t('连接')}
                    </Button>
                    <Button
                      variant='text'
                      theme='primary'
                      size='small'
                      loading={checkingId === connection.id}
                      onClick={() => handleCheck(connection)}
                    >
                      {t('检查')}
                    </Button>
                    <Button variant='text' theme='primary' size='small' onClick={() => openEdit(connection)}>
                      {t('编辑')}
                    </Button>
                    <Popconfirm
                      content={t('确认删除连接「{name}」？正在进行的会话也会被关闭。', { name: connection.name })}
                      onConfirm={() => handleDelete(connection)}
                    >
                      <Button variant='text' theme='danger' size='small'>
                        {t('删除')}
                      </Button>
                    </Popconfirm>
                  </Space>
                );
              },
            },
          ]}
        />
        <ConnectionForm
          key={formKey}
          visible={formVisible}
          connection={editing}
          onClose={() => setFormVisible(false)}
          onSaved={() => reload()}
        />
        {/* 打开的终端由终端仓库管理；同一连接已有会话时复用它。 */}
        <TerminalDialog />
        <Dialog
          header={checkResult ? t('检查结果 · {name}', { name: checkResult.name }) : ''}
          visible={Boolean(checkResult)}
          width={600}
          footer={false}
          destroyOnClose
          onClose={() => setCheckResult(undefined)}
          onCancel={() => setCheckResult(undefined)}
        >
          {checkResult && <CheckResult report={checkResult.report} />}
        </Dialog>
      </Card>
    </>
  );
});
