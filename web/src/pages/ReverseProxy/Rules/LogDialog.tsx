import React, { useCallback, useEffect, useState } from 'react';
import { Button, Dialog, MessagePlugin, Space } from 'tdesign-react';
import CompactTable from 'components/CompactTable';
import { useI18n } from 'i18n';
import { AccessLog, listAllLogs, listRuleLogs } from 'services/webservice';
import { formatTime } from 'pages/PortForward/format';
import Style from './rules.module.less';

interface ILogDialogProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /**
   * 展示范围：`rule` 为单条规则的访问日志，`all` 为全部规则合并后的运行日志。
   */
  mode: 'rule' | 'all';
  /** mode 为 rule 时的规则 id。 */
  ruleId?: string;
  /** mode 为 rule 时的规则名称，用于弹窗标题。 */
  ruleName?: string;
  /** 关闭弹窗。 */
  onClose: () => void;
}

/**
 * 访问日志弹窗，单规则与“运行日志”共用。打开时拉取一次，之后可手动刷新。
 * 日志只保存在服务内存中，服务重启后清空，因此这里只做展示。
 */
export default function LogDialog({ visible, mode, ruleId, ruleName, onClose }: ILogDialogProps) {
  const { t } = useI18n();
  const [logs, setLogs] = useState<AccessLog[]>([]);
  const [loading, setLoading] = useState(false);

  /** 按当前范围拉取日志。 */
  const load = useCallback(async () => {
    if (mode === 'rule' && !ruleId) {
      return;
    }
    setLoading(true);
    try {
      const list = mode === 'all' ? await listAllLogs() : await listRuleLogs(ruleId as string);
      setLogs(list);
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('读取日志失败'));
    } finally {
      setLoading(false);
    }
  }, [mode, ruleId, t]);

  // 每次打开弹窗时重新拉取。
  useEffect(() => {
    if (visible) {
      load();
    }
  }, [visible, load]);

  const title =
    mode === 'all' ? t('运行日志（全部规则）') : ruleName ? t('访问日志：{name}', { name: ruleName }) : t('访问日志');

  return (
    <Dialog header={title} visible={visible} width={960} footer={false} onClose={onClose} destroyOnClose>
      <Space className={Style.logToolbar}>
        <Button size='small' variant='outline' loading={loading} onClick={load}>
          {t('刷新')}
        </Button>
        <span className={Style.hint}>{t('访问日志保存在内存中，服务重启后清空')}</span>
      </Space>
      <CompactTable
        rowKey='log-key'
        size='small'
        loading={loading}
        data={logs.map((log, index) => ({ ...log, 'log-key': `${log.time}-${log.client_ip}-${index}` }))}
        maxHeight={420}
        columns={[
          { colKey: 'time', title: t('时间'), width: 170, cell: ({ row }) => formatTime(row.time) },
          { colKey: 'client_ip', title: t('客户端'), width: 140 },
          { colKey: 'method', title: t('方法'), width: 80 },
          { colKey: 'host', title: 'Host', width: 170 },
          { colKey: 'path', title: t('路径'), ellipsis: true, minWidth: 160 },
          {
            colKey: 'status',
            title: t('状态码'),
            width: 80,
            cell: ({ row }) => <span className={statusClass(row.status)}>{row.status}</span>,
          },
          { colKey: 'backend', title: t('后端地址'), width: 180, cell: ({ row }) => row.backend || '-' },
          { colKey: 'duration_ms', title: t('耗时(ms)'), width: 90 },
          {
            colKey: 'sub_rule_name',
            title: t('子规则'),
            width: 120,
            cell: ({ row }) => row.sub_rule_name || t('默认规则'),
          },
        ]}
        empty={t('暂无访问记录')}
      />
    </Dialog>
  );
}

/** 状态码的颜色：2xx/3xx 正常，4xx/5xx 使用警示色。 */
function statusClass(status: number): string {
  if (status >= 500) {
    return Style.statusError;
  }
  if (status >= 400) {
    return Style.statusWarn;
  }
  return Style.statusOk;
}
