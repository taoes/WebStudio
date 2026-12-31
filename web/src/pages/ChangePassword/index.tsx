import React, { memo, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { Button, Card, Form, Input, MessagePlugin, type FormInstanceFunctions, type SubmitContext } from 'tdesign-react';
import { useAppDispatch } from 'modules/store';
import { clearSession } from 'modules/user';
import { post } from 'utils/request';
import { LOGIN_PATH } from 'utils/auth';
import { useI18n } from 'i18n';

import Style from './index.module.less';
import { CheckIcon } from 'tdesign-icons-react';

const { FormItem } = Form;

/** 新密码最少字符数，与服务端 `auth::MIN_PASSWORD_LEN` 保持一致。 */
const MIN_PASSWORD_LEN = 6;
/** 新密码最多字符数，与服务端 `auth::MAX_PASSWORD_LEN` 保持一致。 */
const MAX_PASSWORD_LEN = 128;

interface IChangePasswordForm {
  oldPassword: string;
  newPassword: string;
  confirmPassword: string;
}

/**
 * 修改密码页。提交成功后服务端会使当前登录态失效，因此清除本地登录态并回到登录页，
 * 由用户使用新密码重新登录。
 */
export default memo(() => {
  const dispatch = useAppDispatch();
  const navigate = useNavigate();
  const formRef = useRef<FormInstanceFunctions>();
  const [submitting, setSubmitting] = useState(false);
  const { t } = useI18n();

  const onSubmit = async (ctx: SubmitContext) => {
    if (ctx.validateResult !== true) {
      return;
    }
    const values = formRef.current?.getFieldsValue?.(true) as IChangePasswordForm | undefined;
    if (!values) {
      return;
    }
    if (values.newPassword !== values.confirmPassword) {
      MessagePlugin.error(t('两次输入的新密码不一致'));
      return;
    }
    if (values.newPassword === values.oldPassword) {
      MessagePlugin.error(t('新密码不能与原密码相同'));
      return;
    }

    setSubmitting(true);
    try {
      await post('/api/auth/password', {
        old_password: values.oldPassword,
        new_password: values.newPassword,
      });
      MessagePlugin.success(t('密码已修改，请使用新密码重新登录'));
      dispatch(clearSession());
      navigate(LOGIN_PATH, { replace: true });
    } catch (err) {
      // 原密码错误、新密码不合规等业务错误，展示服务端返回的提示
      MessagePlugin.error(err instanceof Error ? err.message : t('修改密码失败'));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Card title={t('修改密码')} bordered>
      <Form ref={formRef} className={Style.form} labelWidth={120} onSubmit={onSubmit}>
        <FormItem
          label={t('原密码')}
          name='oldPassword'
          rules={[{ required: true, message: t('请输入原密码'), type: 'error' }]}
        >
          <Input type='password' clearable placeholder={t('请输入原密码')} />
        </FormItem>
        <FormItem
          label={t('新密码')}
          name='newPassword'
          rules={[
            { required: true, message: t('请输入新密码'), type: 'error' },
            { min: MIN_PASSWORD_LEN, message: t('新密码至少 {n} 位', { n: MIN_PASSWORD_LEN }), type: 'error' },
            { max: MAX_PASSWORD_LEN, message: t('新密码不能超过 {n} 位', { n: MAX_PASSWORD_LEN }), type: 'error' },
          ]}
        >
          <Input
            type='password'
            clearable
            placeholder={t('{min} 到 {max} 个字符', { min: MIN_PASSWORD_LEN, max: MAX_PASSWORD_LEN })}
          />
        </FormItem>
        <FormItem
          label={t('确认新密码')}
          name='confirmPassword'
          rules={[{ required: true, message: t('请再次输入新密码'), type: 'error' }]}
        >
          <Input type='password' clearable placeholder={t('再次输入新密码')} />
        </FormItem>
        <FormItem>
          <Button icon={<CheckIcon />} type='submit' theme='primary' loading={submitting}>
            {t('确认修改')}
          </Button>
        </FormItem>
      </Form>
    </Card>
  );
});
