import React, { memo } from 'react';
import { Card, Select, Space } from 'tdesign-react';
import { LOCALES, Locale, useI18n } from 'i18n';
import {
  ColorSection,
  ElementSwitchSection,
  LayoutSection,
  MenuThemeSection,
  ThemeModeSection,
} from './PageConfig';
import NotificationSection from './NotificationSection';

/**
 * 设置页：按功能分块展示，每块一个独立卡片，依次为界面语言、主题模式、菜单主题、主题色、导航布局、元素开关、通知设置。
 * 页面配置原先在顶栏设置按钮打开的右侧抽屉中，现统一放在本页；顶栏设置按钮改为跳转到本页。
 */
export default memo(() => {
  const { locale, setLocale, t } = useI18n();

  return (
    <Space direction='vertical' size='large' style={{ width: '100%' }}>
      <Card title={t('界面语言')} bordered>
        <Space align='center'>
          <span>{t('语言')}</span>
          {/* 选项带国旗前缀，宽度固定，避免中英文切换时布局抖动 */}
          <Select
            style={{ width: 160 }}
            value={locale}
            options={LOCALES}
            onChange={(value) => setLocale(value as Locale)}
          />
        </Space>
        <p>{t('切换后立即生效，并记住本次选择。')}</p>
      </Card>

      <ThemeModeSection />
      <MenuThemeSection />
      <ColorSection />
      <LayoutSection />
      <ElementSwitchSection />
      <NotificationSection />
    </Space>
  );
});
