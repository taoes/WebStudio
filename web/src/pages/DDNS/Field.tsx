import React from 'react';
import Style from './ddns.module.less';

interface IFieldProps {
  /** 左侧标签。 */
  label: string;
  /** 控件下方的提示文字，可选。 */
  hint?: string;
  /** 右侧的控件。 */
  children: React.ReactNode;
}

/**
 * 表单的一行：左侧标签，右侧控件，控件下方可选提示。
 * 动态域名的弹窗共用此布局，保证各表单的对齐方式一致。
 */
export default function Field({ label, hint, children }: IFieldProps) {
  return (
    <div className={Style.field}>
      <div className={Style.label}>{label}</div>
      <div className={Style.control}>
        {children}
        {hint && <div className={Style.hint}>{hint}</div>}
      </div>
    </div>
  );
}
