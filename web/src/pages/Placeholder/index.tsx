import { Card } from 'tdesign-react';
import { useI18n } from 'i18n';

interface IPlaceholderProps {
  /** 页面标题，与菜单文字保持一致 */
  title: string;
  /** 对应 lucky 管理后台的页面 hash（如 #portforward），便于对照迁移 */
  source: string;
}

/**
 * 功能页占位组件：菜单结构已与 lucky 对齐，具体功能页面实现后替换对应路由即可。
 */
export default function Placeholder({ title, source }: IPlaceholderProps) {
  const { t } = useI18n();
  return (
    <Card title={t(title)} bordered>
      {t('该功能尚未实现，对应 lucky 管理后台页面')} <code>{source}</code>{t('。')}
    </Card>
  );
}
