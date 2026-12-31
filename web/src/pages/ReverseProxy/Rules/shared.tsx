import React from 'react';
import { Tag } from 'tdesign-react';
import { useI18n } from 'i18n';
import Style from './rules.module.less';

/**
 * 表单一行：左侧标签，右侧控件，可选的提示文字放在控件下方。
 * 与端口转发的表单保持同样的布局，便于用户在各模块之间保持一致的操作体验。
 * @param label 左侧标签文字
 * @param hint 控件下方的提示
 * @param pending 为 true 时在标签后显示“暂未生效”标记，表示该项只保存、尚未生效
 * @param pendingText 自定义标记文字，默认“暂未生效”
 */
export function Field({
  label,
  hint,
  pending,
  pendingText,
  children,
}: {
  label: string;
  hint?: string;
  pending?: boolean;
  pendingText?: string;
  children: React.ReactNode;
}) {
  return (
    <div className={Style.fieldRow}>
      <div className={Style.fieldLabel}>
        <span>{label}</span>
        {pending && <PendingTag text={pendingText} />}
      </div>
      <div className={Style.fieldControl}>
        {children}
        {hint && <div className={Style.fieldHint}>{hint}</div>}
      </div>
    </div>
  );
}

/**
 * 表单的分组区块：带边框与标题，与 DDNS 任务表单的分组样式一致。
 * @param title 分组标题
 * @param pending 为 true 时在标题后显示“暂未生效”标记（整组都只保存、尚未生效）
 * @param action 标题右侧的操作按钮，如“添加子规则”
 */
export function Section({
  title,
  pending,
  action,
  children,
}: {
  title: string;
  pending?: boolean;
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <div className={Style.section}>
      <div className={Style.sectionHeader}>
        <div className={Style.sectionTitle}>
          <span>{title}</span>
          {pending && <PendingTag />}
        </div>
        {action}
      </div>
      {children}
    </div>
  );
}

/**
 * “暂未生效”灰色小标签。字段只保存、尚未参与转发时使用，让用户明确知道它现在不起作用。
 * @param text 标签文字，默认“暂未生效”
 */
export function PendingTag({ text }: { text?: string }) {
  const { t } = useI18n();
  return (
    <Tag size='small' variant='light' theme='default' className={Style.pendingTag}>
      {text ?? t('暂未生效')}
    </Tag>
  );
}
