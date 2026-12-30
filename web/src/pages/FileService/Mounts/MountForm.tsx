import React, { useEffect, useState } from 'react';
import { Drawer, Input, MessagePlugin } from 'tdesign-react';
import { createMount, Mount, MountSpec, updateMount } from 'services/fileservice';
import { useI18n } from 'i18n';
import { Field, MOUNT_NAME_PATTERN } from '../shared';

/** 本地路径是否为绝对路径：Unix 以 / 开头，Windows 以盘符加 \ 或 / 开头。 */
const isAbsolutePath = (value: string) => value.startsWith('/') || /^[A-Za-z]:[\\/]/.test(value);

interface MountFormProps {
  /** 是否显示抽屉。 */
  visible: boolean;
  /** 编辑的目录；为空表示新增。 */
  mount?: Mount;
  /** 关闭抽屉。 */
  onClose: () => void;
  /** 保存成功后回调，用于刷新列表。 */
  onSaved: () => void;
}

/**
 * 共享目录的新增与编辑抽屉。点击空白遮罩即可关闭。
 * 校验在前端先做一遍，给出即时提示；服务端仍会再次校验并返回准确原因。
 */
export default function MountForm({ visible, mount, onClose, onSaved }: MountFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(mount);
  const [name, setName] = useState('');
  const [path, setPath] = useState('');
  const [submitting, setSubmitting] = useState(false);

  // 每次打开时用当前目录回填表单。
  useEffect(() => {
    if (visible) {
      setName(mount?.name ?? '');
      setPath(mount?.path ?? '');
    }
  }, [visible, mount]);

  const handleSubmit = async () => {
    const spec: MountSpec = { name: name.trim(), path: path.trim() };
    if (!MOUNT_NAME_PATTERN.test(spec.name)) {
      MessagePlugin.warning(t('名称只能包含字母、数字、下划线和连字符，长度 1-32 位'));
      return;
    }
    if (!isAbsolutePath(spec.path)) {
      MessagePlugin.warning(t('本地路径必须是绝对路径'));
      return;
    }
    setSubmitting(true);
    try {
      if (mount) {
        await updateMount(mount.id, spec);
        MessagePlugin.success(t('共享目录已保存'));
      } else {
        await createMount(spec);
        MessagePlugin.success(t('共享目录已添加'));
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
      header={t(isEdit ? '编辑共享目录' : '添加共享目录')}
      visible={visible}
      size='520px'
      confirmBtn={{ content: t(isEdit ? '保存' : '添加'), loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      onClose={onClose}
      closeOnOverlayClick
      destroyOnClose
    >
      <div style={{ paddingRight: 8 }}>
        <Field label={t('名称')} hint={t('客户端访问时使用的路径名，例如 movies，字母、数字、下划线和连字符，1-32 位')}>
          <Input value={name} placeholder='movies' maxlength={32} onChange={(value) => setName(String(value))} />
        </Field>
        <Field label={t('本地路径')} hint={t('服务器上的绝对路径，例如 /volume1/media')}>
          <Input value={path} placeholder='/volume1/media' onChange={(value) => setPath(String(value))} />
        </Field>
      </div>
    </Drawer>
  );
}
