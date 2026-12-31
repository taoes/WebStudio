import React, { memo } from 'react';
import { useNavigate } from 'react-router-dom';
import { Button, Popup, Badge, Dropdown, Space } from 'tdesign-react';
import {
  ChevronDownIcon,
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
import { useI18n } from 'i18n';
import Style from './HeaderIcon.module.less';

const { DropdownMenu, DropdownItem } = Dropdown;

/**
 * 默认管理员的登录名。登录接口与存储仍使用该登录名，仅在界面上映射为显示名称。
 * 其他账号不做翻译，直接显示原用户名。
 */
const ADMIN_LOGIN_NAME = 'admin';

export default memo(() => {
  const dispatch = useAppDispatch();
  const navigate = useNavigate();
  const { userInfo } = useAppSelector(selectUser);
  const { t } = useI18n();

  // 显示名称：仅 admin 账号映射为“系统管理员”（英文为 Admin），其他账号显示原用户名；未登录时显示“未登录”
  const displayName = userInfo.username
    ? userInfo.username === ADMIN_LOGIN_NAME
      ? t('系统管理员')
      : userInfo.username
    : t('未登录');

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
          <UserCircleIcon className={Style.icon} />
          <span className={Style.text}>{displayName}</span>
          <ChevronDownIcon className={Style.icon} />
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
