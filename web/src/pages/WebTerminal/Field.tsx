import React from 'react';

interface FieldProps {
  /** 左侧标签文字。 */
  label: string;
  /** 控件下方的提示。 */
  hint?: React.ReactNode;
  /** 右侧控件。 */
  children: React.ReactNode;
}

/**
 * Web 终端连接弹窗共用的表单行：左侧标签，右侧控件，控件下方可选提示。
 * 与网络唤醒、文件服务的 Field 样式保持一致，单独放在本目录避免跨模块依赖。
 */
export default function Field({ label, hint, children }: FieldProps) {
  return (
    <div style={{ display: 'flex', alignItems: 'flex-start', marginBottom: 16 }}>
      <div style={{ width: 120, flexShrink: 0, paddingTop: 6, textAlign: 'right', paddingRight: 16 }}>{label}</div>
      <div style={{ flex: 1, minWidth: 0 }}>
        {children}
        {hint && <div style={{ marginTop: 4, fontSize: 12, color: 'var(--td-text-color-placeholder)' }}>{hint}</div>}
      </div>
    </div>
  );
}
