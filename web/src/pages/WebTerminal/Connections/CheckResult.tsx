import React from 'react';
import { Tag } from 'tdesign-react';
import { useI18n } from 'i18n';
import { WebTerminalCheckReport, WebTerminalCheckStatus, WebTerminalCheckStep } from 'services/webterminal';

/** 各状态的标签颜色。 */
const STATUS_THEMES: Record<WebTerminalCheckStatus, 'success' | 'danger' | 'default'> = {
  ok: 'success',
  failed: 'danger',
  skipped: 'default',
};

/** 输出文本的样式：等宽字体，超长时可滚动。 */
const OUTPUT_STYLE: React.CSSProperties = {
  margin: '6px 0 0',
  padding: 8,
  maxHeight: 160,
  overflow: 'auto',
  whiteSpace: 'pre-wrap',
  wordBreak: 'break-all',
  fontFamily: 'var(--td-font-family-code, monospace)',
  fontSize: 12,
  background: 'var(--td-bg-color-secondarycontainer)',
  borderRadius: 'var(--td-radius-default)',
};

interface CheckResultProps {
  /** 检查报告。 */
  report: WebTerminalCheckReport;
}

/**
 * 联通性检查结果：整体结论，加上 ping、连接、测试命令三步的状态与说明。
 * ping 失败只作参考（服务器可能禁用 ICMP），不影响整体结论。
 */
export default function CheckResult({ report }: CheckResultProps) {
  const { t } = useI18n();
  const labels: Record<WebTerminalCheckStatus, string> = {
    ok: t('通过'),
    failed: t('失败'),
    skipped: t('跳过'),
  };
  const rows: Array<{ key: string; title: string; step: WebTerminalCheckStep }> = [
    { key: 'ping', title: 'ping', step: report.ping },
    { key: 'connect', title: t('连接'), step: report.connect },
    { key: 'command', title: t('测试命令'), step: report.command },
  ];

  return (
    <div>
      <Tag theme={report.ok ? 'success' : 'danger'} variant='light' style={{ marginBottom: 12 }}>
        {report.ok ? t('联通性检查通过') : t('联通性检查未通过')}
      </Tag>
      {rows.map(({ key, title, step }) => (
        <div
          key={key}
          style={{
            display: 'flex',
            gap: 12,
            padding: '8px 0',
            borderBottom: '1px solid var(--td-component-stroke)',
          }}
        >
          <div style={{ width: 72, flexShrink: 0, fontWeight: 500 }}>{title}</div>
          <div style={{ width: 48, flexShrink: 0 }}>
            <Tag theme={STATUS_THEMES[step.status]} variant='light'>
              {labels[step.status]}
            </Tag>
          </div>
          <div style={{ flex: 1, minWidth: 0 }}>
            <div style={{ wordBreak: 'break-all' }}>
              {step.message}
              {step.latencyMs !== undefined && ` · ${step.latencyMs} ms`}
            </div>
            {step.output && <pre style={OUTPUT_STYLE}>{step.output}</pre>}
          </div>
        </div>
      ))}
    </div>
  );
}
