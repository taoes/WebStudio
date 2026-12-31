import React, { memo, useState } from 'react';
import { Button, Card, Input, MessagePlugin, Popconfirm, Space, Table } from 'tdesign-react';
import { deleteMount, Mount } from 'services/fileservice';
import { useI18n } from 'i18n';
import { useFileServiceState, useListView, WarningsAlert } from '../shared';
import MountForm from './MountForm';
import { FolderAddIcon, RefreshIcon } from 'tdesign-icons-react';

/**
 * 共享目录列表页：每个目录以名称对外提供，WebDAV 等协议共用这里的配置。
 * 支持关键词过滤、倒序展示与分页；删除目录会同时移除用户对它的授权。
 */
export default memo(() => {
  const { t } = useI18n();
  const { state, loading, reload } = useFileServiceState();
  const [formVisible, setFormVisible] = useState(false);
  const [editing, setEditing] = useState<Mount | undefined>(undefined);
  const [formKey, setFormKey] = useState(0);

  const mounts = state?.mounts ?? [];
  const view = useListView<Mount>(mounts, (mount) => [mount.name, mount.path]);

  const openCreate = () => {
    setEditing(undefined);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const openEdit = (mount: Mount) => {
    setEditing(mount);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const handleDelete = async (mount: Mount) => {
    try {
      await deleteMount(mount.id);
      MessagePlugin.success(t('共享目录已删除'));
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
        title={t('共享目录')}
        actions={
          <Space>
            <Button icon={<RefreshIcon />} variant='outline' onClick={() => reload()}>
              {t('刷新')}
            </Button>
            <Button icon={<FolderAddIcon />} theme='primary' onClick={openCreate}>
              {t('添加共享目录')}
            </Button>
          </Space>
        }
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12, gap: 12 }}>
          <span style={{ fontSize: 12, color: 'var(--td-text-color-placeholder)' }}>
            {t('共享目录是 WebDAV、FTP、DLNA 等服务共用的文件来源，修改后即时生效。')}
          </span>
          <Input
            clearable
            style={{ width: 240 }}
            placeholder={t('搜索名称或路径')}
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
          empty={t('暂无共享目录，点击「添加共享目录」开始配置')}
          columns={[
            { colKey: 'name', title: t('名称'), width: 160, ellipsis: true },
            { colKey: 'path', title: t('本地路径'), ellipsis: true },
            {
              colKey: 'operation',
              title: t('操作'),
              width: 140,
              cell: ({ row }) => (
                <Space size={4}>
                  <Button size='small' variant='text' theme='primary' onClick={() => openEdit(row)}>
                    {t('编辑')}
                  </Button>
                  <Popconfirm
                    content={t('确认删除共享目录「{name}」？相关用户的授权会一并移除。', { name: row.name })}
                    onConfirm={() => handleDelete(row)}
                  >
                    <Button size='small' variant='text' theme='danger'>
                      {t('删除')}
                    </Button>
                  </Popconfirm>
                </Space>
              ),
            },
          ]}
        />
        <MountForm
          key={formKey}
          visible={formVisible}
          mount={editing}
          onClose={() => setFormVisible(false)}
          onSaved={reload}
        />
      </Card>
    </>
  );
});
