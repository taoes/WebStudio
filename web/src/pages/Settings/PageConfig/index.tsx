import React, { memo } from 'react';
import { Card, Radio, Select, Switch } from 'tdesign-react';
import { useAppDispatch, useAppSelector } from 'modules/store';
import {
  selectGlobal,
  toggleShowHeader,
  toggleShowBreadcrumbs,
  toggleShowFooter,
  switchTheme,
  switchColor,
  switchLayout,
  switchMenuTheme,
  openSystemTheme,
  ELayout,
} from 'modules/global';
import { ETheme } from 'types/index.d';
import { LOCALES, Locale, useI18n } from 'i18n';
import RadioColor from './RadioColor';

import Style from './index.module.less';

/**
 * 界面设置：语言、主题、菜单、布局与显示元素合并为一个卡片，每项为一行（左侧名称与说明，右侧控件），
 * 行与行之间用分隔线隔开，避免每项各占一块区域。
 */

enum ESettingTheme {
  system,
}

/**
 * 菜单配色的选项。'follow' 表示跟随页面主题（store 中为 null）。
 */
const MENU_FOLLOW = 'follow';

/** 一行设置：左侧为名称与可选说明，右侧为控件。 */
const SettingRow = ({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) => (
  <div className={Style.row}>
    <div className={Style.rowLabel}>
      <div className={Style.rowTitle}>{label}</div>
      {hint && <div className={Style.rowHint}>{hint}</div>}
    </div>
    <div className={Style.rowControl}>{children}</div>
  </div>
);

export default memo(() => {
  const dispatch = useAppDispatch();
  const globalState = useAppSelector(selectGlobal);
  const { locale, setLocale, t } = useI18n();

  // 选项名称需要随语言变化，因此在渲染时生成
  const themeOptions = [
    { value: ETheme.light, label: t('明亮') },
    { value: ETheme.dark, label: t('黑暗') },
    { value: ESettingTheme.system, label: t('跟随系统') },
  ];

  const layoutOptions = [
    { value: ELayout.side, label: t('侧边导航') },
    { value: ELayout.top, label: t('顶部导航') },
    { value: ELayout.mix, label: t('混合导航') },
  ];

  const handleThemeSwitch = (value: any) => {
    if (value === ESettingTheme.system) {
      dispatch(openSystemTheme());
    } else {
      dispatch(switchTheme(value));
      dispatch(switchColor(globalState.color));
    }
  };

  // 只接受明亮/黑暗，其余取值（含 null）都视为跟随页面主题
  const handleMenuThemeSwitch = (value: unknown) => {
    dispatch(switchMenuTheme(value === ETheme.light || value === ETheme.dark ? value : null));
  };

  return (
    <Card title={t('界面设置')} bordered>
      <SettingRow label={t('界面语言')} hint={t('切换后立即生效，并记住本次选择。')}>
        <Select
          style={{ width: 160 }}
          value={locale}
          options={LOCALES}
          onChange={(value) => setLocale(value as Locale)}
        />
      </SettingRow>

      <SettingRow label={t('主题模式')}>
        <Radio.Group
          variant='default-filled'
          value={globalState.systemTheme ? ESettingTheme.system : globalState.theme}
          onChange={handleThemeSwitch}
        >
          {themeOptions.map((option) => (
            <Radio.Button key={String(option.value)} value={option.value}>
              {option.label}
            </Radio.Button>
          ))}
        </Radio.Group>
      </SettingRow>

      <SettingRow label={t('菜单主题')}>
        <Radio.Group
          variant='default-filled'
          value={globalState.menuTheme ?? MENU_FOLLOW}
          onChange={(value) => handleMenuThemeSwitch(value === MENU_FOLLOW ? null : value)}
        >
          <Radio.Button value={MENU_FOLLOW}>{t('跟随主题')}</Radio.Button>
          <Radio.Button value={ETheme.light}>{t('明亮')}</Radio.Button>
          <Radio.Button value={ETheme.dark}>{t('黑暗')}</Radio.Button>
        </Radio.Group>
      </SettingRow>

      <SettingRow label={t('主题色')}>
        <RadioColor defaultValue={globalState.color} onChange={(value) => dispatch(switchColor(value))} />
      </SettingRow>

      <SettingRow label={t('导航布局')}>
        <Radio.Group
          variant='default-filled'
          value={globalState.layout}
          onChange={(value) => dispatch(switchLayout(value as ELayout))}
        >
          {layoutOptions.map((option) => (
            <Radio.Button key={option.value} value={option.value}>
              {option.label}
            </Radio.Button>
          ))}
        </Radio.Group>
      </SettingRow>

      <SettingRow label={t('显示 Header')}>
        <Switch value={globalState.showHeader} onChange={() => dispatch(toggleShowHeader())} />
      </SettingRow>

      <SettingRow label={t('显示 Breadcrumbs')}>
        <Switch value={globalState.showBreadcrumbs} onChange={() => dispatch(toggleShowBreadcrumbs())} />
      </SettingRow>

      <SettingRow label={t('显示 Footer')}>
        <Switch value={globalState.showFooter} onChange={() => dispatch(toggleShowFooter())} />
      </SettingRow>
    </Card>
  );
});
