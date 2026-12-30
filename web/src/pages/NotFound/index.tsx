import { Card } from 'tdesign-react';
import { useI18n } from 'i18n';

/** 404 页面：未匹配的路由统一显示这里 */
export default function NotFound() {
  const { t } = useI18n();
  return (
    <Card title={t('页面不存在')} bordered>
      {t('你访问的页面不存在，请从左侧菜单选择功能。')}
    </Card>
  );
}
