import { memo, useCallback, useEffect, useState } from 'react';
import { Button, Dialog, MessagePlugin, Space, Tag, Tooltip } from 'tdesign-react';
import CompactTable from 'components/CompactTable';
import { getTaskLogs, SyncLog, SyncLogRecord } from 'services/ddns';
import { useI18n } from 'i18n';
import { formatUnix, getLogTriggerText, getRecordStateText, getWebhookStateText } from '../format';
import Style from '../ddns.module.less';

/** 日志弹窗打开期间的自动刷新间隔。 */
const LOG_REFRESH_INTERVAL = 5000;

/** 悬浮提示的样式：限制宽度并允许长单词换行，保证长内容（如错误信息）完整可读。 */
const TOOLTIP_STYLE = { maxWidth: '480px', wordBreak: 'break-all', whiteSpace: 'pre-wrap' } as const;

interface ILogDialogProps {
  /** 任务 id。 */
  taskId: string;
  /** 任务名称，用于标题。 */
  taskName: string;
  /** 关闭弹窗。 */
  onClose: () => void;
}

/** 单行省略文本：超出列宽时截断，完整内容通过悬浮展示。空文本显示占位符。 */
const EllipsisText = memo(({ text, className }: { text: string; className?: string }) => {
  if (!text) {
    return <span className={Style.hintText}>—</span>;
  }
  return (
    <Tooltip content={text} overlayStyle={TOOLTIP_STYLE}>
      <span className={`${Style.ellipsis} ${className ?? ''}`}>{text}</span>
    </Tooltip>
  );
});

/** 域名结果中的一行：类型、域名、状态、值各占一段，任一段超出都省略，完整描述通过悬浮展示。 */
const RecordLine = memo(({ record }: { record: SyncLogRecord }) => {
  // 组件自身订阅语言变化：父组件重渲染时此组件可能因 memo 被跳过，需要自己刷新文字。
  useI18n();
  const state = getRecordStateText()[record.state];
  const full = [record.record_type, record.fqdn, state.text, record.value, record.message]
    .filter(Boolean)
    .join('  ');
  return (
    <Tooltip content={full} overlayStyle={TOOLTIP_STYLE}>
      <div className={Style.recordLine}>
        <Tag size="small" variant="light" className={Style.noShrink}>
          {record.record_type}
        </Tag>
        <span className={`${Style.ellipsis} ${Style.recordText}`}>{record.fqdn}</span>
        <Tag size="small" theme={state.theme} variant="light" className={Style.noShrink}>
          {state.text}
        </Tag>
        <span className={`${Style.ellipsis} ${Style.recordText} ${Style.mono}`}>{record.value}</span>
      </div>
    </Tooltip>
  );
});

/**
 * 单个任务的同步日志弹窗。只展示真正调用过服务商接口的执行（有更新或出错），以及手动执行的记录。
 * 日志保存在服务端（按任务写入文件），服务重启后仍保留；弹窗打开期间每 5 秒刷新一次。
 * 表格采用固定布局，所有文本单行省略，完整内容通过悬浮展示。
 */
export default memo(({ taskId, taskName, onClose }: ILogDialogProps) => {
  const { t } = useI18n();
  const [logs, setLogs] = useState<SyncLog[]>([]);
  const [loading, setLoading] = useState(false);
  // 触发来源与 Webhook 结果的文字，每次渲染时按当前语言取得。
  const triggerText = getLogTriggerText();
  const webhookText = getWebhookStateText();

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setLogs(await getTaskLogs(taskId));
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('读取日志失败'));
    } finally {
      setLoading(false);
    }
  }, [taskId, t]);

  useEffect(() => {
    load();
    const timer = window.setInterval(load, LOG_REFRESH_INTERVAL);
    return () => window.clearInterval(timer);
  }, [load]);

  return (
    <Dialog
      header={t('同步日志 · {name}', { name: taskName })}
      visible
      width={1040}
      top="6vh"
      footer={false}
      onClose={onClose}
      destroyOnClose
    >
      <Space direction="vertical" size={12} style={{ width: '100%' }}>
        <Space size={8} align="center">
          <Button size="small" variant="outline" loading={loading} onClick={load}>
            {t('刷新')}
          </Button>
          <span className={Style.hintText}>
            {t('共 {n} 条，最新的在前；日志保存在服务端，服务重启后仍保留，最多 200 条。', { n: logs.length })}
          </span>
        </Space>
        {logs.length === 0 ? (
          <div className={Style.hintBlock}>{t('暂无日志。定时检测只在域名有更新或出错时记录，手动执行总会记录。')}</div>
        ) : (
          <CompactTable
            rowKey="key"
            size="small"
            maxHeight="70vh"
            tableLayout="fixed"
            data={logs.map((log, index) => ({ ...log, key: `${log.time}-${index}` }))}
            columns={[
              {
                colKey: 'time',
                title: t('时间'),
                width: 170,
                cell: ({ row }) => <span className={Style.nowrap}>{formatUnix(row.time)}</span>,
              },
              {
                colKey: 'trigger',
                title: t('来源'),
                width: 88,
                cell: ({ row }) => (
                  <Tag theme={triggerText[row.trigger].theme} variant="light">
                    {triggerText[row.trigger].text}
                  </Tag>
                ),
              },
              {
                colKey: 'ip',
                title: t('获取到的 IP'),
                width: 170,
                cell: ({ row }) =>
                  !row.ipv4 && !row.ipv6 ? (
                    <span className={Style.hintText}>—</span>
                  ) : (
                    <div className={Style.stack}>
                      {row.ipv4 && <EllipsisText text={t('IPv4：{ip}', { ip: row.ipv4 })} className={Style.mono} />}
                      {row.ipv6 && <EllipsisText text={t('IPv6：{ip}', { ip: row.ipv6 })} className={Style.mono} />}
                    </div>
                  ),
              },
              {
                colKey: 'records',
                title: t('域名结果'),
                cell: ({ row }) =>
                  row.records.length === 0 ? (
                    <span className={Style.hintText}>—</span>
                  ) : (
                    <div className={Style.stack}>
                      {row.records.map((record) => (
                        <RecordLine key={`${record.fqdn}-${record.record_type}`} record={record} />
                      ))}
                    </div>
                  ),
              },
              {
                colKey: 'error',
                title: t('错误'),
                width: 200,
                cell: ({ row }) => <EllipsisText text={row.error} className={Style.errorText} />,
              },
              {
                colKey: 'webhook',
                title: 'Webhook',
                width: 90,
                cell: ({ row }) => {
                  const state = webhookText[row.webhook_state];
                  if (!state) {
                    return <span className={Style.hintText}>—</span>;
                  }
                  const tag = (
                    <Tag theme={state.theme} variant="light" className={Style.noShrink}>
                      {state.text}
                    </Tag>
                  );
                  return row.webhook_message ? (
                    <Tooltip content={row.webhook_message} overlayStyle={TOOLTIP_STYLE}>
                      {tag}
                    </Tooltip>
                  ) : (
                    tag
                  );
                },
              },
            ]}
          />
        )}
      </Space>
    </Dialog>
  );
});
