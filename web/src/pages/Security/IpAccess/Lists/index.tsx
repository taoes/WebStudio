import React, { memo, useState } from 'react';
import { Alert, Button, Card, MessagePlugin, Popconfirm, Space, Table, Tag } from 'tdesign-react';
import { deleteIpRule, IpRule, IpRuleKind } from 'services/ipaccess';
import { useI18n } from 'i18n';
import { MODE_LABELS, useIpAccess } from '../shared';
import RuleForm from './RuleForm';
import { AddIcon, RefreshIcon } from 'tdesign-icons-react';

/** 名单标题的中文原文，按种类区分。 */
const TITLES: Record<IpRuleKind, string> = {
  whitelist: '白名单列表',
  blacklist: '黑名单列表',
};

interface IpRuleListsProps {
  /** 名单种类：whitelist 为白名单，blacklist 为黑名单；白名单与黑名单共用本组件。 */
  kind: IpRuleKind;
}

/**
 * IP 白名单或黑名单列表页：增删改规则，并提示当前访问模式是否启用了本名单。
 * 名单可以先配置，只有切换到对应模式后才会生效；当前访问 IP 作为参考展示。
 */
export default memo(({ kind }: IpRuleListsProps) => {
  const { t } = useI18n();
  const { state, loading, reload } = useIpAccess();
  const [formVisible, setFormVisible] = useState(false);
  const [editing, setEditing] = useState<IpRule | undefined>(undefined);
  const [formKey, setFormKey] = useState(0);

  const rules = state ? state[kind] : [];
  // 只有当前模式与本名单种类一致时，本名单才会生效
  const enabled = state?.mode === kind;

  const openCreate = () => {
    setEditing(undefined);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const openEdit = (rule: IpRule) => {
    setEditing(rule);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  /** 删除规则，成功后刷新列表。 */
  const handleDelete = async (rule: IpRule) => {
    try {
      await deleteIpRule(kind, rule.id);
      MessagePlugin.success(t('规则已删除'));
      await reload();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('删除失败'));
    }
  };

  return (
    <>
      {state && (
        <Alert
          theme={enabled ? 'success' : 'warning'}
          style={{ marginBottom: 12 }}
          message={
            <>
              <div>
                {t('当前访问模式：{mode}', { mode: t(MODE_LABELS[state.mode]) })}
                {' · '}
                {t('当前访问 IP：{ip}', { ip: state.clientIp || '-' })}
              </div>
              {!enabled && <div>{t('当前模式未启用本名单，请在「访问设置」中切换模式后生效')}</div>}
            </>
          }
        />
      )}
      <Card
        bordered
        title={t(TITLES[kind])}
        actions={
          <Space>
            <Button icon={<RefreshIcon />} variant='outline' onClick={() => reload()}>
              {t('刷新')}
            </Button>
            <Button icon={<AddIcon />} theme='primary' onClick={openCreate}>
              {t('添加')}
            </Button>
          </Space>
        }
      >
        <div style={{ marginBottom: 12, fontSize: 12, color: 'var(--td-text-color-placeholder)' }}>
          {t('IP 或网段支持 IPv4 与 IPv6，例如 192.168.1.10 或 10.0.0.0/8。')}
        </div>
        <Table
          rowKey='id'
          size='small'
          loading={loading}
          data={rules}
          empty={t('暂无规则，点击「添加」开始配置')}
          columns={[
            {
              colKey: 'ip',
              title: t('IP 或网段'),
              ellipsis: true,
              cell: ({ row }) => <Tag variant='light'>{row.ip}</Tag>,
            },
            {
              colKey: 'remark',
              title: t('备注'),
              ellipsis: true,
              cell: ({ row }) => row.remark || '-',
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
                  <Popconfirm content={t('确认删除规则「{ip}」？', { ip: row.ip })} onConfirm={() => handleDelete(row)}>
                    <Button size='small' variant='text' theme='danger'>
                      {t('删除')}
                    </Button>
                  </Popconfirm>
                </Space>
              ),
            },
          ]}
        />
        <RuleForm
          key={formKey}
          visible={formVisible}
          kind={kind}
          rule={editing}
          onClose={() => setFormVisible(false)}
          onSaved={() => reload()}
        />
      </Card>
    </>
  );
});
