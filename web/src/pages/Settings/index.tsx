import React, { memo } from 'react';
import { Space } from 'tdesign-react';
import AppearanceSettings from './PageConfig';
import NotificationSection from './NotificationSection';

/**
 * 设置页：分为两个卡片，“界面设置”集中了语言、主题、菜单、布局与显示元素，“通知设置”单独成块。
 * 页面配置原先在顶栏设置按钮打开的右侧抽屉中，现统一放在本页；顶栏设置按钮改为跳转到本页。
 */
export default memo(() => (
  <Space direction='vertical' size='large' style={{ width: '100%' }}>
    <AppearanceSettings />
    <NotificationSection />
  </Space>
));
