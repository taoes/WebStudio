import React, { useEffect, useState } from 'react';
import { Checkbox, Drawer, Input, MessagePlugin, Switch, Tag } from 'tdesign-react';
import { createUser, Grant, Mount, updateUser, User, UserSpec } from 'services/fileservice';
import { useI18n } from 'i18n';
import { Field, USERNAME_PATTERN } from '../shared';

interface UserFormProps {
  /** 是否显示抽屉。 */
  visible: boolean;
  /** 编辑的用户；为空表示新增。 */
  user?: User;
  /** 全部共享目录，用于生成授权列表。 */
  mounts: Mount[];
  /** 关闭抽屉。 */
  onClose: () => void;
  /** 保存成功后回调，用于刷新列表。 */
  onSaved: () => void;
}

/**
 * 文件服务用户的新增与编辑抽屉。用户只用于 FTP、WebDAV 等文件服务登录，与管理后台账号相互独立。
 * 授权按共享目录逐项勾选，并可单独设置只读或可写。
 */
export default function UserForm({ visible, user, mounts, onClose, onSaved }: UserFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(user);
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [grants, setGrants] = useState<Grant[]>([]);
  const [submitting, setSubmitting] = useState(false);

  // 每次打开时用当前用户回填；新增时授权默认为空。
  useEffect(() => {
    if (visible) {
      setUsername(user?.username ?? '');
      setPassword('');
      setGrants(user?.grants ?? []);
    }
  }, [visible, user]);

  const grantOf = (mountId: string) => grants.find((grant) => grant.mountId === mountId);

  /** 勾选或取消某个共享目录的授权；取消勾选时同时清除可写设置。 */
  const toggleMount = (mountId: string, checked: boolean) => {
    setGrants((prev) => {
      const rest = prev.filter((grant) => grant.mountId !== mountId);
      return checked ? [...rest, { mountId, writable: false }] : rest;
    });
  };

  /** 修改某个共享目录的可写设置。 */
  const setWritable = (mountId: string, writable: boolean) => {
    setGrants((prev) => prev.map((grant) => (grant.mountId === mountId ? { ...grant, writable } : grant)));
  };

  const handleSubmit = async () => {
    const name = username.trim();
    if (!USERNAME_PATTERN.test(name)) {
      MessagePlugin.warning(t('用户名只能包含字母、数字、点、下划线和连字符，长度 1-32 位'));
      return;
    }
    if (!isEdit && password.length === 0) {
      MessagePlugin.warning(t('新增用户必须设置密码'));
      return;
    }
    const spec: UserSpec = { username: name, grants };
    // 编辑时密码为空表示不修改，因此只有填写了才会提交 password 字段。
    if (password.length > 0) {
      spec.password = password;
    }
    setSubmitting(true);
    try {
      if (user) {
        await updateUser(user.id, spec);
        MessagePlugin.success(t('用户已保存'));
      } else {
        await createUser(spec);
        MessagePlugin.success(t('用户已添加'));
      }
      onSaved();
      onClose();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存失败'));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Drawer
      header={t(isEdit ? '编辑用户' : '添加用户')}
      visible={visible}
      size='560px'
      confirmBtn={{ content: t(isEdit ? '保存' : '添加'), loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      onClose={onClose}
      closeOnOverlayClick
      destroyOnClose
    >
      <div style={{ paddingRight: 8 }}>
        <Field label={t('用户名')}>
          <Input value={username} maxlength={32} placeholder='alice' onChange={(value) => setUsername(String(value))} />
        </Field>
        <Field label={t('密码')} hint={isEdit ? t('留空表示不修改密码') : t('新增用户必须设置密码')}>
          <Input
            type='password'
            value={password}
            autocomplete='new-password'
            placeholder={isEdit ? t('不修改请留空') : ''}
            onChange={(value) => setPassword(String(value))}
          />
        </Field>
        <Field label={t('授权目录')} hint={t('只有勾选的共享目录可被该用户访问；可写开关关闭时为只读')}>
          {mounts.length === 0 ? (
            <span style={{ color: 'var(--td-text-color-placeholder)' }}>{t('暂无共享目录，请先在「共享目录」中添加')}</span>
          ) : (
            mounts.map((mount) => {
              const grant = grantOf(mount.id);
              return (
                <div key={mount.id} style={{ display: 'flex', alignItems: 'center', gap: 12, marginBottom: 8 }}>
                  <Checkbox checked={Boolean(grant)} onChange={(checked) => toggleMount(mount.id, checked)}>
                    <Tag size='small' variant='light'>
                      {mount.name}
                    </Tag>
                  </Checkbox>
                  <span style={{ fontSize: 12, color: 'var(--td-text-color-secondary)' }}>{t('可写')}</span>
                  <Switch
                    size='small'
                    disabled={!grant}
                    value={grant?.writable ?? false}
                    onChange={(value) => setWritable(mount.id, value)}
                  />
                </div>
              );
            })
          )}
        </Field>
      </div>
    </Drawer>
  );
}
