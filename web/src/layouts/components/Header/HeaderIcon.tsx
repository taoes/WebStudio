import React, { memo } from 'react';
import { useNavigate } from 'react-router-dom';
import { Button, Popup, Badge, Dropdown, Select, Space } from 'tdesign-react';
import {
  Icon,
  LogoGithubIcon,
  MailIcon,
  HelpCircleIcon,
  SettingIcon,
  LockOnIcon,
  PoweroffIcon,
  UserCircleIcon,
} from 'tdesign-icons-react';
import { useAppDispatch, useAppSelector } from 'modules/store';
import { toggleSetting } from 'modules/global';
import { logout, selectUser } from 'modules/user';
import { LOGIN_PATH } from 'utils/auth';
import { LOCALES, Locale, useI18n } from 'i18n';
import Style from './HeaderIcon.module.less';

const { DropdownMenu, DropdownItem } = Dropdown;

export default memo(() => {
  const dispatch = useAppDispatch();
  const navigate = useNavigate();
  const { userInfo } = useAppSelector(selectUser);
  const { locale, setLocale, t } = useI18n();

  const gotoWiki = () => {
    window.open('https://tdesign.tencent.com/react/overview');
  };

  const gotoGitHub = () => {
    window.open('https://github.com/Tencent/tdesign-react-starter');
  };

  // 下拉菜单各项用 value 区分：1 个人中心，2 修改密码，3 退出登录（退出只走 onClick，不跳转）
  const clickHandler = (data: any) => {
    if (data.value === 1) {
      navigate('/user/index');
    } else if (data.value === 2) {
      navigate('/user/password');
    }
  };
  const handleLogout = async () => {
    // 先通知服务端清空会话，再清除本地登录态并回到登录页
    await dispatch(logout());
    navigate(LOGIN_PATH, { replace: true });
  };

  return (
    <Space align='center'>
      {/* 语言切换：选项带国旗前缀，偏好保存在 localStorage，默认中文 */}
      <Select
        className={Style.langSelect}
        value={locale}
        options={LOCALES}
        onChange={(value) => setLocale(value as Locale)}
      />
      <Badge className={Style.badge} count={6} dot={false} maxCount={99} shape='circle' showZero={false} size='medium'>
        <Button className={Style.menuIcon} shape='square' size='large' variant='text' icon={<MailIcon />} />
      </Badge>
      <Popup content={t('代码仓库')} placement='bottom' showArrow destroyOnClose>
        <Button
          className={Style.menuIcon}
          shape='square'
          size='large'
          variant='text'
          onClick={gotoGitHub}
          icon={<LogoGithubIcon />}
        />
      </Popup>
      <Popup content={t('帮助文档')} placement='bottom' showArrow destroyOnClose>
        <Button
          className={Style.menuIcon}
          shape='square'
          size='large'
          variant='text'
          onClick={gotoWiki}
          icon={<HelpCircleIcon />}
        />
      </Popup>
      <Dropdown trigger={'click'} onClick={clickHandler}>
        <Button variant='text' className={Style.dropdown}>
          <Icon name='user-circle' className={Style.icon} />
          <span className={Style.text}>{userInfo.username || t('未登录')}</span>
          <Icon name='chevron-down' className={Style.icon} />
        </Button>
        <DropdownMenu>
          <DropdownItem value={1}>
            <div className={Style.dropItem}>
              <UserCircleIcon />
              <span>{t('个人中心')}</span>
            </div>
          </DropdownItem>
          <DropdownItem value={2}>
            <div className={Style.dropItem}>
              <LockOnIcon />
              <span>{t('修改密码')}</span>
            </div>
          </DropdownItem>
          <DropdownItem value={3} onClick={handleLogout}>
            <div className={Style.dropItem}>
              <PoweroffIcon />
              <span>{t('退出登录')}</span>
            </div>
          </DropdownItem>
        </DropdownMenu>
      </Dropdown>
      <Popup content={t('页面设置')} placement='bottom' showArrow destroyOnClose>
        <Button
          className={Style.menuIcon}
          shape='square'
          size='large'
          variant='text'
          onClick={() => dispatch(toggleSetting())}
          icon={<SettingIcon />}
        />
      </Popup>
    </Space>
  );
});
