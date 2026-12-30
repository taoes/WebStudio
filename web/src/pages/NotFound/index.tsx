import { Card } from 'tdesign-react';

/** 404 页面：未匹配的路由统一显示这里 */
export default function NotFound() {
  return (
    <Card title="页面不存在" bordered>
      你访问的页面不存在，请从左侧菜单选择功能。
    </Card>
  );
}
