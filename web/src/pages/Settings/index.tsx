import React, { memo } from 'react';
import { Card, Select, Space } from 'tdesign-react';
import { LOCALES, Locale, useI18n } from 'i18n';

/**
 * 设置页：目前提供界面语言切换。
 * 语言选项原先位于顶栏，移入设置页后行为不变：切换即时生效，偏好保存在 localStorage（由 i18n 模块负责写入）。
 */
export default memo(() => {
  const { locale, setLocale, t } = useI18n();

  return (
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
  );
});
