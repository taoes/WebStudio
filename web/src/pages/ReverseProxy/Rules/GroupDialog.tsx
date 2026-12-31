import React, { useEffect, useState } from 'react';
import { Button, Dialog, Input, MessagePlugin, Popconfirm, Space } from 'tdesign-react';
import { AddIcon, CheckIcon, DeleteIcon, EditIcon } from 'tdesign-icons-react';
import { createGroup, listGroups, removeGroup, renameGroup } from 'services/webservice';
import { useI18n } from 'i18n';

/**
 * 分组变更说明：父组件据此同步已打开的表单草稿。
 * - rename：规则里引用 `from` 的分组改为 `to`；
 * - remove：规则里引用 `name` 的分组取消关联（改为未分组）。
 */
export type GroupChange = { type: 'rename'; from: string; to: string } | { type: 'remove'; name: string };

/**
 * 把一次分组变更应用到子规则（或默认规则）上，返回新的对象；不受影响时原样返回。
 * 与服务端的 `retarget_group` 语义一致：删除即取消关联，即分组置为空串。
 */
export function applyGroupChange<T extends { group: string }>(sub: T, change: GroupChange): T {
  if (change.type === 'rename') {
    return sub.group === change.from ? { ...sub, group: change.to } : sub;
  }
  return sub.group === change.name ? { ...sub, group: '' } : sub;
}

interface IGroupDialogProps {
  /** 是否显示弹窗。打开时重新读取分组列表。 */
  visible: boolean;
  /** 关闭弹窗。 */
  onClose: () => void;
  /**
   * 分组列表发生变化后回调，传入最新列表。
   * 新增分组时 `change` 为空；重命名与删除时带上变更说明。
   */
  onChanged: (groups: string[], change?: GroupChange) => void;
}

/**
 * 分组管理弹窗：分组是一个普通的名称列表，用于给 Web 服务的子规则归类。
 * 删除分组时，已关联该分组的子规则与默认规则会取消关联（改为未分组），规则本身保留。
 */
export default function GroupDialog({ visible, onClose, onChanged }: IGroupDialogProps) {
  const { t } = useI18n();
  const [groups, setGroups] = useState<string[]>([]);
  const [newName, setNewName] = useState('');
  // 正在重命名的分组：原名与输入框中的新名。为 null 时没有进行中的重命名。
  const [editing, setEditing] = useState<{ name: string; value: string } | null>(null);
  const [busy, setBusy] = useState(false);

  // 每次打开时重新读取，避免显示其他页面留下的旧数据。
  useEffect(() => {
    if (!visible) {
      return;
    }
    setEditing(null);
    setNewName('');
    listGroups()
      .then(setGroups)
      .catch((err) => MessagePlugin.error(err instanceof Error ? err.message : t('读取分组失败')));
  }, [visible, t]);

  /**
   * 执行一次分组变更。成功后同步本地列表并通知父组件；失败只提示，保留弹窗状态便于修正。
   */
  const run = async (action: () => Promise<string[]>, change?: GroupChange): Promise<boolean> => {
    setBusy(true);
    try {
      const list = await action();
      setGroups(list);
      onChanged(list, change);
      return true;
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('操作失败'));
      return false;
    } finally {
      setBusy(false);
    }
  };

  /** 新增分组。 */
  const add = async () => {
    if (await run(() => createGroup(newName))) {
      setNewName('');
    }
  };

  /** 保存重命名。 */
  const saveRename = async () => {
    if (!editing) {
      return;
    }
    const from = editing.name;
    const to = editing.value.trim();
    if (await run(() => renameGroup(from, to), { type: 'rename', from, to })) {
      setEditing(null);
    }
  };

  return (
    <Dialog header={t('分组管理')} visible={visible} footer={false} width={480} destroyOnClose onClose={onClose}>
      <Space direction='vertical' size='small' style={{ width: '100%' }}>
        <Space>
          <Input
            value={newName}
            placeholder={t('输入分组名称')}
            style={{ width: 280 }}
            onChange={(value) => setNewName(value)}
            onEnter={add}
          />
          <Button icon={<AddIcon />} theme='primary' loading={busy} onClick={add}>
            {t('添加分组')}
          </Button>
        </Space>

        {groups.length === 0 && <div style={{ color: 'var(--td-text-color-placeholder)' }}>{t('暂无分组')}</div>}

        {groups.map((name) =>
          editing?.name === name ? (
            <Space key={name}>
              <Input
                value={editing.value}
                style={{ width: 280 }}
                onChange={(value) => setEditing({ name, value })}
                onEnter={saveRename}
              />
              <Button icon={<CheckIcon />} variant='text' theme='primary' loading={busy} onClick={saveRename}>
                {t('保存')}
              </Button>
              <Button variant='text' disabled={busy} onClick={() => setEditing(null)}>
                {t('取消')}
              </Button>
            </Space>
          ) : (
            <Space key={name} align='center'>
              <span style={{ display: 'inline-block', width: 280, overflow: 'hidden', textOverflow: 'ellipsis' }}>{name}</span>
              <Button
                icon={<EditIcon />}
                variant='text'
                theme='primary'
                disabled={busy}
                onClick={() => setEditing({ name, value: name })}
              >
                {t('重命名')}
              </Button>
              <Popconfirm
                content={t('删除后，已关联该分组的服务会改为未分组，确定删除？')}
                onConfirm={() => run(() => removeGroup(name), { type: 'remove', name })}
              >
                <Button icon={<DeleteIcon />} variant='text' theme='danger' disabled={busy}>
                  {t('删除')}
                </Button>
              </Popconfirm>
            </Space>
          ),
        )}
      </Space>
    </Dialog>
  );
}
