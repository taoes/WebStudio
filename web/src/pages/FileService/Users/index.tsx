import React, { memo, useState } from 'react';
import { Button, Card, Input, MessagePlugin, Popconfirm, Space, Table, Tag } from 'tdesign-react';
import { deleteUser, User } from 'services/fileservice';
import { useI18n } from 'i18n';
import { useFileServiceState, useListView, WarningsAlert } from '../shared';
import UserForm from './UserForm';
import { RefreshIcon, UserAddIcon } from 'tdesign-icons-react';

/**
 * 文件服务用户列表页：管理用于 FTP、WebDAV 登录的独立账号及其目录授权。
 * 支持关键词过滤、倒序展示与分页；删除用户后该账号立即无法登录。
 */
export default memo(() => {
  const { t } = useI18n();
  const { state, loading, reload } = useFileServiceState();
  const [formVisible, setFormVisible] = useState(false);
  const [editing, setEditing] = useState<User | undefined>(undefined);
  const [formKey, setFormKey] = useState(0);

  const users = state?.users ?? [];
  const mounts = state?.mounts ?? [];
  const mountName = (mountId: string) => mounts.find((mount) => mount.id === mountId)?.name ?? mountId;
  const view = useListView<User>(users, (user) => [user.username]);

  const openCreate = () => {
    setEditing(undefined);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const openEdit = (user: User) => {
    setEditing(user);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const handleDelete = async (user: User) => {
    try {
      await deleteUser(user.id);
      MessagePlugin.success(t('用户已删除'));
      await reload();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('删除失败'));
    }
  };

  return (
    <>
      {state && <WarningsAlert warnings={state.warnings} />}
      <Card
        bordered
        title={t('用户列表')}
        actions={
          <Space>
            <Button icon={<RefreshIcon />} variant='outline' onClick={() => reload()}>
              {t('刷新')}
            </Button>
            <Button icon={<UserAddIcon />} theme='primary' onClick={openCreate}>
              {t('添加用户')}
            </Button>
          </Space>
        }
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12, gap: 12 }}>
          <span style={{ fontSize: 12, color: 'var(--td-text-color-placeholder)' }}>
            {t('文件服务账号与管理后台账号相互独立，密码仅以哈希形式保存。')}
          </span>
          <Input
            clearable
            style={{ width: 240 }}
            placeholder={t('搜索用户名')}
            value={view.keyword}
            onChange={(value) => view.setKeyword(String(value))}
          />
        </div>
        <Table
          rowKey='id'
          size='small'
          loading={loading}
          data={view.pageData}
          pagination={view.pagination}
          empty={t('暂无文件服务用户，点击「添加用户」开始配置')}
          columns={[
            { colKey: 'username', title: t('用户名'), width: 180, ellipsis: true },
            {
              colKey: 'grants',
              title: t('授权目录'),
              ellipsis: true,
              cell: ({ row }) =>
                row.grants.length === 0 ? (
                  <span style={{ color: 'var(--td-text-color-placeholder)' }}>{t('未授权')}</span>
                ) : (
                  <Space size={4} breakLine>
                    {row.grants.map((grant) => (
                      <Tag key={grant.mountId} size='small' variant='light' theme={grant.writable ? 'primary' : 'default'}>
                        {mountName(grant.mountId)} · {grant.writable ? t('可写') : t('只读')}
                      </Tag>
                    ))}
                  </Space>
                ),
            },
            {
              colKey: 'operation',
              title: t('操作'),
              width: 140,
              cell: ({ row }) => (
                <Space size={4}>
                  <Button size='small' variant='text' theme='primary' onClick={() => openEdit(row)}>
                    {t('编辑')}
                  </Button>
                  <Popconfirm content={t('确认删除用户「{name}」？', { name: row.username })} onConfirm={() => handleDelete(row)}>
                    <Button size='small' variant='text' theme='danger'>
                      {t('删除')}
                    </Button>
                  </Popconfirm>
                </Space>
              ),
            },
          ]}
        />
        <UserForm
          key={formKey}
          visible={formVisible}
          user={editing}
          mounts={mounts}
          onClose={() => setFormVisible(false)}
          onSaved={reload}
        />
      </Card>
    </>
  );
});
