import { memo, useCallback, useEffect, useState } from 'react';
import { Alert, Button, Card, MessagePlugin, Popconfirm, Space, Switch, Table, Tag, Tooltip } from 'tdesign-react';
import {
  deleteTask,
  listTasks,
  RecordStatus,
  RecordType,
  removeDomain,
  resolveFqdn,
  setDomainEnabled,
  setTaskEnabled,
  syncDomain,
  TaskView,
  triggerTask,
} from 'services/ddns';
import { t, useI18n } from 'i18n';
import { formatUnix, getRecordStateText, getWebhookStateText } from '../format';
import Style from '../ddns.module.less';
import LogDialog from './LogDialog';
import TaskForm from './TaskForm';
import { AddIcon, RefreshIcon } from 'tdesign-icons-react';
import AddressLink, { httpUrl } from 'components/AddressLink';

/** 列表自动刷新间隔，用于更新同步状态与时间。 */
const REFRESH_INTERVAL = 5000;

/**
 * 服务商的展示名称。写成函数：名称需要在调用时翻译，模块加载时求值会固定为当时的语言。
 * 未知的服务商原样显示。
 */
const getProviderLabel = (provider: string): string => {
  const labels: Record<string, string> = { aliyun: t('阿里云'), cloudflare: 'Cloudflare' };
  return labels[provider] ?? provider;
};

/** 域名表格的一行：配置中的一个域名，并关联它的运行状态。 */
interface IDomainRow {
  /** 表格行键：记录下标加域名序号。 */
  key: string;
  /** 所属记录下标。 */
  record: number;
  /** 配置中的域名文本。 */
  name: string;
  /** 展开后的完整域名。 */
  fqdn: string;
  /** 记录类型。 */
  recordType: RecordType;
  /** 所属记录的备注。 */
  remark: string;
  /** 域名自身的同步开关（配置值，不含任务开关）。 */
  syncEnabled: boolean;
  /** 运行状态，尚未执行时为 undefined。 */
  status?: RecordStatus;
}

/**
 * 把任务的记录展开为域名行。运行状态按完整域名与记录类型匹配，与服务端的状态键一致。
 */
function buildDomainRows(task: TaskView): IDomainRow[] {
  const rows: IDomainRow[] = [];
  task.records.forEach((record, recordIndex) => {
    record.domains.forEach((domain, domainIndex) => {
      const fqdn = resolveFqdn(domain.name, task.zone);
      rows.push({
        key: `${recordIndex}-${domainIndex}`,
        record: recordIndex,
        name: domain.name,
        fqdn,
        recordType: record.record_type,
        remark: record.remark,
        syncEnabled: domain.sync_enabled,
        status: task.status.records.find((item) => item.fqdn === fqdn && item.record_type === record.record_type),
      });
    });
  });
  return rows;
}

/**
 * 域名行的状态标签。任务关闭时域名维护一并关闭，优先显示“任务已停用”；
 * 其次是域名自身的开关，最后才是服务端的同步结果。
 */
function domainStateTag(task: TaskView, row: IDomainRow) {
  if (!task.enabled) {
    return <Tag variant="light">{t('任务已停用')}</Tag>;
  }
  if (!row.syncEnabled) {
    return <Tag variant="light">{t('已关闭')}</Tag>;
  }
  if (!row.status) {
    return <Tag variant="light">{t('等待首次执行')}</Tag>;
  }
  const text = getRecordStateText()[row.status.state];
  return <Tag theme={text.theme} variant="light">{text.text}</Tag>;
}

/**
 * 动态域名任务列表页：每个任务一张卡片，展示开关、运行中的 IP、各域名的同步状态与最近错误，
 * 并提供手动同步、编辑与删除。列表每 5 秒自动刷新。
 */
export default memo(() => {
  const { t } = useI18n();
  // Webhook 结果的文字，每次渲染时按当前语言取得。
  const webhookText = getWebhookStateText();
  const [tasks, setTasks] = useState<TaskView[]>([]);
  const [loading, setLoading] = useState(false);
  // 表单弹窗：编辑的任务与显示状态；formKey 每次打开递增，保证表单重新初始化。
  const [formVisible, setFormVisible] = useState(false);
  const [editing, setEditing] = useState<TaskView | undefined>(undefined);
  const [formKey, setFormKey] = useState(0);
  // 加载配置时发现的问题，非空时在页面顶部提示用户修正 ddns.toml。
  const [warnings, setWarnings] = useState<string[]>([]);
  // 正在切换开关或同步的任务 id，避免重复点击。
  const [busy, setBusy] = useState<string | null>(null);
  // 正在操作的域名行（任务 id 加行键），避免重复点击。
  const [busyDomain, setBusyDomain] = useState<string | null>(null);
  // 同步日志弹窗所属的任务，为 undefined 时不显示。
  const [logTask, setLogTask] = useState<TaskView | undefined>(undefined);

  const refresh = useCallback(async () => {
    try {
      const result = await listTasks();
      setTasks(result.list);
      setWarnings(result.warnings);
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('读取任务失败'));
    }
  }, [t]);

  // 首次进入加载一次，之后定时刷新状态。
  useEffect(() => {
    setLoading(true);
    refresh().finally(() => setLoading(false));
    const timer = window.setInterval(refresh, REFRESH_INTERVAL);
    return () => window.clearInterval(timer);
  }, [refresh]);

  /** 打开新增或编辑弹窗。 */
  const openForm = (task?: TaskView) => {
    setEditing(task);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  /** 切换任务开关。 */
  const handleToggle = async (task: TaskView, enabled: boolean) => {
    setBusy(task.id);
    try {
      await setTaskEnabled(task.id, enabled);
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('操作失败'));
    } finally {
      setBusy(null);
    }
  };

  /** 手动触发同步。服务端在后台执行，这里只提示已提交。 */
  const handleSync = async (task: TaskView) => {
    setBusy(task.id);
    try {
      await triggerTask(task.id);
      MessagePlugin.success(t('已触发同步，稍后刷新查看结果'));
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('触发失败'));
    } finally {
      setBusy(null);
    }
  };

  /** 切换单个域名的同步开关。 */
  const handleDomainToggle = async (task: TaskView, row: IDomainRow, enabled: boolean) => {
    setBusyDomain(`${task.id}-${row.key}`);
    try {
      await setDomainEnabled(task.id, { record: row.record, name: row.name }, enabled);
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('操作失败'));
    } finally {
      setBusyDomain(null);
    }
  };

  /** 手动执行单个域名。与任务开关无关，服务端在后台执行。 */
  const handleDomainSync = async (task: TaskView, row: IDomainRow) => {
    setBusyDomain(`${task.id}-${row.key}`);
    try {
      await syncDomain(task.id, { record: row.record, name: row.name });
      MessagePlugin.success(t('已提交执行 {fqdn}，稍后刷新查看结果', { fqdn: row.fqdn }));
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('触发失败'));
    } finally {
      setBusyDomain(null);
    }
  };

  /** 从任务中删除单个域名。 */
  const handleDomainRemove = async (task: TaskView, row: IDomainRow) => {
    setBusyDomain(`${task.id}-${row.key}`);
    try {
      await removeDomain(task.id, { record: row.record, name: row.name });
      MessagePlugin.success(t('已删除域名 {fqdn}', { fqdn: row.fqdn }));
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('删除失败'));
    } finally {
      setBusyDomain(null);
    }
  };

  /** 删除任务。 */
  const handleDelete = async (task: TaskView) => {
    try {
      await deleteTask(task.id);
      MessagePlugin.success(t('任务已删除'));
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('删除失败'));
    }
  };

  return (
    <div className={Style.page}>
      {warnings.length > 0 && (
        <Alert
          theme="warning"
          message={
            <>
              <div>{t('ddns.toml 存在 {n} 处问题（已跳过，原始内容保留在文件中），请修正后重启服务：', { n: warnings.length })}</div>
              {warnings.map((warning) => (
                <div key={warning}>{warning}</div>
              ))}
            </>
          }
        />
      )}
      <Card
        title={t('动态域名任务')}
        headerBordered
        actions={
          <Space>
            <Button icon={<RefreshIcon />} variant="outline" onClick={() => refresh()} loading={loading}>
              {t('刷新')}
            </Button>
            <Button icon={<AddIcon />} theme="primary" onClick={() => openForm()}>
              {t('添加任务')}
            </Button>
          </Space>
        }
      >
        {tasks.length === 0 && !loading && (
          <div className={Style.empty}>{t('还没有动态域名任务，点击右上角“添加任务”开始配置。')}</div>
        )}
        {tasks.map((task) => {
          const { status } = task;
          const providerLabel = getProviderLabel(task.provider);
          return (
            <div key={task.id} className={Style.taskCard}>
              <div className={Style.taskHeader}>
                <Space align="center" size={10}>
                  <Tag theme="primary" variant="light-outline">
                    {providerLabel}
                  </Tag>
                  <span className={Style.taskName}>{task.name || task.zone}</span>
                  <Tooltip content={task.config_error && !task.enabled ? t('配置无效，请先编辑修正') : ''} disabled={!task.config_error || task.enabled}>
                    <span>
                      <Switch
                        value={task.enabled}
                        disabled={Boolean(task.config_error) && !task.enabled}
                        loading={busy === task.id}
                        onChange={(value) => handleToggle(task, Boolean(value))}
                      />
                    </span>
                  </Tooltip>
                </Space>
                <Space size={8}>
                  <Button size="small" variant="outline" theme="primary" loading={busy === task.id} onClick={() => handleSync(task)}>
                    {t('手动同步')}
                  </Button>
                  <Button size="small" variant="outline" onClick={() => setLogTask(task)}>
                    {t('同步日志')}
                  </Button>
                  <Button size="small" variant="outline" onClick={() => openForm(task)}>
                    {t('编辑')}
                  </Button>
                  <Popconfirm content={t('确认删除任务「{name}」？', { name: task.name || task.zone })} onConfirm={() => handleDelete(task)}>
                    <Button size="small" variant="outline" theme="danger">
                      {t('删除')}
                    </Button>
                  </Popconfirm>
                </Space>
              </div>

              <div className={Style.taskMeta}>
                <span>
                  {t('IPv4：')}<code>{status.ipv4 || '—'}</code>
                </span>
                <span>
                  {t('IPv6：')}<code>{status.ipv6 || '—'}</code>
                </span>
                <span>{t('上次同步：')}{formatUnix(status.last_sync_time)}</span>
                <span>{t('上次执行：')}{formatUnix(status.last_work_time)}</span>
                {task.debug && <Tag variant="light">{t('调试')}</Tag>}
                {webhookText[status.webhook_state] && (
                  <Tooltip content={status.webhook_message || '—'}>
                    <Tag theme={webhookText[status.webhook_state]!.theme} variant="light">
                      {webhookText[status.webhook_state]!.text}
                    </Tag>
                  </Tooltip>
                )}
                {!task.running && <Tag variant="light">{t('已停用')}</Tag>}
              </div>

              {task.config_error && (
                <Alert
                  theme="error"
                  message={t('配置无效，任务不会运行：{error}。请点击“编辑”修正，或直接删除该任务。', { error: task.config_error })}
                />
              )}
              {status.last_error && <div className={Style.taskError}>{t('最近错误：{error}', { error: status.last_error })}</div>}

              {task.records.length === 0 ? (
                <div className={Style.hintBlock}>{t('还没有解析记录，点击“编辑”添加。')}</div>
              ) : (
                <Table
                  rowKey="key"
                  size="small"
                  data={buildDomainRows(task)}
                  columns={[
                    {
                      colKey: 'fqdn',
                      title: t('域名'),
                      fixed: 'left',
                      cell: ({ row }) => (
                        <Space direction="vertical" size={2}>
                          {/* 域名可复制，并可在新标签页以 http 打开；通配符域名无法直接访问。 */}
                          <AddressLink
                            text={row.fqdn}
                            href={row.fqdn.includes('*') ? undefined : httpUrl(row.fqdn, 80)}
                          />
                          {row.remark && <span className={Style.hintText}>{row.remark}</span>}
                        </Space>
                      ),
                    },
                    { colKey: 'recordType', title: t('类型'), width: 80, cell: ({ row }) => <Tag variant="light">{row.recordType}</Tag> },
                    {
                      colKey: 'value',
                      title: t('当前记录值'),
                      width: 270,
                      cell: ({ row }) => {
                        // 记录值来自最近一次执行时渲染的结果；任务未执行过（或刚重启）时没有值，给出原因。
                        const value = row.status?.value ?? '';
                        if (!value) {
                          return <span className={Style.hintText}>{row.status ? '—' : t('尚未执行')}</span>;
                        }
                        return (
                          <Tooltip content={value}>
                            <code className={`${Style.ellipsis} ${Style.mono} ${Style.valueCell}`}>{value}</code>
                          </Tooltip>
                        );
                      },
                    },
                    {
                      colKey: 'sync',
                      title: t('同步'),
                      width: 80,
                      cell: ({ row }) => (
                        <Tooltip content={task.enabled ? t('关闭后该域名不再自动更新') : t('任务已停用，域名维护一并关闭')}>
                          <span>
                            <Switch
                              value={task.enabled && row.syncEnabled}
                              disabled={!task.enabled}
                              loading={busyDomain === `${task.id}-${row.key}`}
                              onChange={(value) => handleDomainToggle(task, row, Boolean(value))}
                            />
                          </span>
                        </Tooltip>
                      ),
                    },
                    {
                      colKey: 'state',
                      title: t('状态'),
                      cell: ({ row }) => (
                        <Space direction="vertical" size={2}>
                          {domainStateTag(task, row)}
                          {row.status?.message && <span className={Style.hintText}>{row.status.message}</span>}
                          {row.status && <span className={Style.hintText}>{formatUnix(row.status.updated_at)}</span>}
                        </Space>
                      ),
                    },
                    {
                      colKey: 'op',
                      title: t('操作'),
                      width: 130,
                      cell: ({ row }) => (
                        <Space size={4}>
                          <Button
                            size="small"
                            variant="text"
                            theme="primary"
                            loading={busyDomain === `${task.id}-${row.key}`}
                            onClick={() => handleDomainSync(task, row)}
                          >
                            {t('手动执行')}
                          </Button>
                          <Popconfirm content={t('确认从任务中删除域名 {fqdn}？', { fqdn: row.fqdn })} onConfirm={() => handleDomainRemove(task, row)}>
                            <Button size="small" variant="text" theme="danger">
                              {t('删除')}
                            </Button>
                          </Popconfirm>
                        </Space>
                      ),
                    },
                  ]}
                />
              )}
            </div>
          );
        })}
      </Card>

      {logTask && <LogDialog taskId={logTask.id} taskName={logTask.name || logTask.zone} onClose={() => setLogTask(undefined)} />}

      {formVisible && (
        <TaskForm
          key={formKey}
          visible={formVisible}
          task={editing}
          onClose={() => setFormVisible(false)}
          onSaved={refresh}
        />
      )}
    </div>
  );
});
