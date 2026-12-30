import React, { useEffect, useState } from 'react';
import { Dialog, MessagePlugin, Table } from 'tdesign-react';
import { AccessLog, listRuleLogs } from 'services/portforward';
import { formatBytes, formatTime, LOG_RESULT_TEXT } from '../format';

interface ILogDialogProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 规则 id；为空时不请求日志。 */
  ruleId?: string;
  /** 规则名称，用于弹窗标题。 */
  ruleName?: string;
  /** 关闭弹窗。 */
  onClose: () => void;
}

/**
 * 规则的访问日志弹窗：打开时拉取一次最新日志，最新的在前。
 * 日志保存在服务内存中，服务重启后清空，因此这里只做展示，不做持久化相关的处理。
 */
export default function LogDialog({ visible, ruleId, ruleName, onClose }: ILogDialogProps) {
  const [logs, setLogs] = useState<AccessLog[]>([]);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!visible || !ruleId) {
      return;
    }
    setLoading(true);
    listRuleLogs(ruleId)
      .then(setLogs)
      .catch((err: Error) => MessagePlugin.error(err.message))
      .finally(() => setLoading(false));
  }, [visible, ruleId]);

  return (
    <Dialog
      header={`访问日志${ruleName ? `：${ruleName}` : ''}`}
      visible={visible}
      width={900}
      footer={false}
      onClose={onClose}
      destroyOnClose
    >
      <Table
        rowKey='time-client-index'
        size='small'
        loading={loading}
        data={logs.map((log, index) => ({ ...log, 'time-client-index': `${log.time}-${log.client}-${index}` }))}
        maxHeight={420}
        columns={[
          { colKey: 'time', title: '时间', width: 170, cell: ({ row }) => formatTime(row.time) },
          { colKey: 'protocol', title: '协议', width: 70 },
          { colKey: 'client', title: '客户端', width: 180 },
          { colKey: 'target', title: '目标', width: 180 },
          { colKey: 'upload', title: '上行', width: 100, cell: ({ row }) => formatBytes(row.upload) },
          { colKey: 'download', title: '下行', width: 100, cell: ({ row }) => formatBytes(row.download) },
          { colKey: 'duration_ms', title: '耗时(ms)', width: 90 },
          { colKey: 'result', title: '结果', cell: ({ row }) => LOG_RESULT_TEXT[row.result] },
        ]}
        empty='暂无访问记录'
      />
    </Dialog>
  );
}
