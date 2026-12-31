import React, { memo } from 'react';
import { Row, Col, Radio, Switch } from 'tdesign-react';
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
import { useI18n } from 'i18n';
import RadioColor from './RadioColor';
import RadioRect from './RadioRect';

import Light from 'assets/svg/assets-setting-light.svg?component';
import Dark from 'assets/svg/assets-setting-dark.svg?component';
import System from 'assets/svg/assets-setting-auto.svg?component';

import Style from './index.module.less';

enum ESettingTheme {
  system,
}

/**
 * 菜单配色的选项。'follow' 表示跟随页面主题（store 中为 null）。
 */
const MENU_FOLLOW = 'follow';


const layoutList = [
  {
    value: ELayout.side,
    image: 'https://tdesign.gtimg.com/starter/setting/side.png',
  },
  {
    value: ELayout.top,
    image: 'https://tdesign.gtimg.com/starter/setting/top.png',
  },
  {
    value: ELayout.mix,
    image: 'https://tdesign.gtimg.com/starter/setting/mix.png',
  },
];

export default memo(() => {
  const dispatch = useAppDispatch();
  const globalState = useAppSelector(selectGlobal);
  const { t } = useI18n();

  // 主题模式选项的名称需要随语言变化，因此在渲染时生成
  const themeList = [
    {
      value: ETheme.light,
      image: <Light />,
      name: t('明亮'),
    },
    {
      value: ETheme.dark,
      image: <Dark />,
      name: t('黑暗'),
    },
    {
      value: ESettingTheme.system,
      image: <System />,
      name: t('跟随系统'),
    },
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
    <div>
      <div className={Style.settingTitle}>{t('主题模式')}</div>
      <RadioRect
        defaultValue={globalState.systemTheme ? ESettingTheme.system : globalState.theme}
        onChange={handleThemeSwitch}
        options={themeList}
      />

      <div className={Style.settingTitle}>{t('菜单主题')}</div>
      <Radio.Group
        variant='default-filled'
        value={globalState.menuTheme ?? MENU_FOLLOW}
        onChange={(value) => handleMenuThemeSwitch(value === MENU_FOLLOW ? null : value)}
      >
        <Radio.Button value={MENU_FOLLOW}>{t('跟随主题')}</Radio.Button>
        <Radio.Button value={ETheme.light}>{t('明亮')}</Radio.Button>
        <Radio.Button value={ETheme.dark}>{t('黑暗')}</Radio.Button>
      </Radio.Group>

      <div className={Style.settingTitle}>{t('主题色')}</div>
      <RadioColor defaultValue={globalState.color} onChange={(value) => dispatch(switchColor(value))} />

      <div className={Style.settingTitle}>{t('导航布局')}</div>
      <RadioRect
        defaultValue={globalState.layout}
        onChange={(value) => dispatch(switchLayout(value))}
        options={layoutList}
      />

      <div className={Style.settingTitle}>{t('元素开关')}</div>
      <Row justify='space-between'>
        <Col>
          <div className={Style.settingSubTitle}>{t('显示 Header')}</div>
        </Col>
        <Col>
          <Switch size='large' value={globalState.showHeader} onChange={() => dispatch(toggleShowHeader())} />
        </Col>
      </Row>

      <Row justify='space-between'>
        <Col>
          <div className={Style.settingSubTitle}>{t('显示 Breadcrumbs')}</div>
        </Col>
        <Col>
          <Switch size='large' value={globalState.showBreadcrumbs} onChange={() => dispatch(toggleShowBreadcrumbs())} />
        </Col>
      </Row>

      <Row justify='space-between'>
        <Col>
          <div className={Style.settingSubTitle}>{t('显示 Footer')}</div>
        </Col>
        <Col>
          <Switch size='large' value={globalState.showFooter} onChange={() => dispatch(toggleShowFooter())} />
        </Col>
      </Row>
    </div>
  );
});
