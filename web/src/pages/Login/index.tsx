import React, { memo, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import classnames from 'classnames';
import {
  Button,
  Checkbox,
  Form,
  type FormInstanceFunctions,
  Input,
  MessagePlugin,
  type SubmitContext,
} from 'tdesign-react';
import { Select } from 'tdesign-react';
import { BrowseIcon, BrowseOffIcon, LockOnIcon, LoginIcon, UserIcon } from 'tdesign-icons-react';
import { useAppDispatch, useAppSelector } from 'modules/store';
import { selectGlobal } from 'modules/global';
import { login } from 'modules/user';
import { HOME_PATH } from 'utils/auth';
import { LOCALES, Locale, useI18n } from 'i18n';

import Style from './index.module.less';

const { FormItem } = Form;

/** 记住账号时，用户名保存在 localStorage 中的键名。 */
const REMEMBER_KEY = 'webstudio-remember-username';

interface ILoginForm {
  username: string;
  password: string;
}

/**
 * 登录页：布局参考 TDesign React Starter 的登录页（左上标题 + 表单，背景随主题切换）。
 * 只保留账号密码登录，扫码与手机号登录后端暂不支持，因此不提供。
 */
export default memo(() => {
  const globalState = useAppSelector(selectGlobal);
  const dispatch = useAppDispatch();
  const navigate = useNavigate();
  const formRef = useRef<FormInstanceFunctions>();
  const { t, locale, setLocale } = useI18n();

  const [showPassword, setShowPassword] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [rememberUsername, setRememberUsername] = useState(() => Boolean(localStorage.getItem(REMEMBER_KEY)));
  const rememberedUsername = localStorage.getItem(REMEMBER_KEY) || '';

  const onSubmit = async (ctx: SubmitContext) => {
    if (ctx.validateResult !== true) {
      return;
    }
    const values = formRef.current?.getFieldsValue?.(true) as ILoginForm | undefined;
    if (!values) {
      return;
    }

    setSubmitting(true);
    try {
      await dispatch(login({ username: values.username, password: values.password })).unwrap();
      if (rememberUsername) {
        localStorage.setItem(REMEMBER_KEY, values.username);
      } else {
        localStorage.removeItem(REMEMBER_KEY);
      }
      MessagePlugin.success(t('登录成功'));
      navigate(HOME_PATH, { replace: true });
    } catch (err) {
      // unwrap() 抛出的是序列化后的错误对象，取其 message 展示给用户。
      const message = (err as { message?: string })?.message || t('登录失败');
      MessagePlugin.error(message);
    } finally {
      setSubmitting(false);
    }
  };

  /**
   * 在账号或密码输入框中按回车即登录。
   *
   * 不能监听容器的 keydown：TDesign 的 Form 在 <form> 上会对回车调用 preventDefault 并 stopPropagation
   * （见 preventSubmitDefault，默认 true，用于阻止回车刷新页面），事件到不了外层容器。
   * 因此改在输入框的 onEnter 中触发，它在 Form 截断事件之前执行，然后通过表单的 submit 走同一套校验与提交流程。
   * 输入法组合中的回车（如确认拼音候选）不触发登录；登录请求进行中时忽略回车，防止重复提交。
   */
  const handleEnter = (_value: unknown, { e }: { e: React.KeyboardEvent<HTMLInputElement> }) => {
    if (e.nativeEvent.isComposing || submitting) {
      return;
    }
    formRef.current?.submit();
  };

  const isLight = globalState.theme === 'light';

  return (
    <div className={classnames(Style.loginWrapper, isLight ? Style.light : Style.dark)}>
      <div className={Style.localeSwitch}>
        <Select value={locale} options={LOCALES} onChange={(value) => setLocale(value as Locale)} />
      </div>
      <header className={Style.brand}>
        <span className={Style.mark}>W</span>
        <span className={Style.brandName}>WebStudio</span>
      </header>

      <div className={Style.loginContainer}>
        <div className={Style.titleContainer}>
          <h1 className={Style.title}>{t('欢迎登录')}</h1>
          <h1 className={Style.title}>{t('WebStudio 管理后台')}</h1>
          {/* 灰色 slogan：与侧栏保持一致，点明产品的速度与安全特色 */}
          <p className={Style.slogan}>{t('极速服务，安全护航')}</p>
        </div>

        <Form
          ref={formRef}
          className={Style.itemContainer}
          labelWidth={0}
          initialData={{ username: rememberedUsername }}
          onSubmit={onSubmit}
        >
          <FormItem name='username' rules={[{ required: true, message: t('请输入用户名'), type: 'error' }]}>
            <Input size='large' placeholder={t('请输入用户名')} prefixIcon={<UserIcon />} onEnter={handleEnter} />
          </FormItem>
          <FormItem name='password' rules={[{ required: true, message: t('请输入密码'), type: 'error' }]}>
            {/*
              密码框不开启 clearable：TDesign 的 clearable 会在鼠标悬浮且有内容时用“清除”图标替换 suffixIcon，
              移开后又恢复明文按钮，导致明文切换与清除相互冲突。这里只保留一个明确的显示/隐藏切换按钮。
            */}
            <Input
              size='large'
              type={showPassword ? 'text' : 'password'}
              placeholder={t('请输入密码')}
              prefixIcon={<LockOnIcon />}
              onEnter={handleEnter}
              suffixIcon={
                <span
                  className={Style.passwordToggle}
                  role='button'
                  tabIndex={0}
                  aria-label={showPassword ? t('隐藏密码') : t('显示密码')}
                  title={showPassword ? t('隐藏密码') : t('显示密码')}
                  onClick={() => setShowPassword((visible) => !visible)}
                  onKeyDown={(e) => {
                    // 键盘用户可用 Enter / 空格切换，避免只能鼠标操作。
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      setShowPassword((visible) => !visible);
                    }
                  }}
                >
                  {showPassword ? <BrowseIcon /> : <BrowseOffIcon />}
                </span>
              }
            />
          </FormItem>
          <div className={Style.checkContainer}>
            <Checkbox checked={rememberUsername} onChange={(checked: boolean) => setRememberUsername(checked)}>
              {t('记住账号')}
            </Checkbox>
          </div>
          <FormItem className={Style.btnContainer}>
            <Button icon={<LoginIcon />} block size='large' type='submit' loading={submitting}>
              {t('登录')}
            </Button>
          </FormItem>
        </Form>
      </div>

      <footer className={Style.copyright}>WebStudio © {new Date().getFullYear()}</footer>
    </div>
  );
});
