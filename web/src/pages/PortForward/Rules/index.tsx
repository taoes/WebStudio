import React, { memo, useCallback, useEffect, useState } from 'react';
import { Button, Card, MessagePlugin, Popconfirm, Space, Switch, Table, Tag, Tooltip } from 'tdesign-react';
import { deleteRule, listRules, RuleView, setRuleEnabled } from 'services/portforward';
import { formatBytes, STATUS_TEXT } from '../format';
import LogDialog from './LogDialog';
import RuleForm from './RuleForm';

/** 列表自动刷新间隔，用于更新流量与连接数。 */
const REFRESH_INTERVAL = 5000;

/**
 * 转发规则列表页：展示规则配置、运行状态与实时统计，并提供新增、编辑、启停、日志与删除。
 * 列表每 5 秒自动刷新一次；操作成功后立即刷新。
 */
export default memo(() => {
  const [rules, setRules] = useState<RuleView[]>([]);
  const [loading, setLoading] = useState(false);
  // 弹窗状态：编辑的规则、是否显示新增/编辑弹窗、日志弹窗的目标规则。
  const [formVisible, setFormVisible] = useState(false);
  const [editing, setEditing] = useState<RuleView | undefined>(undefined);
  const [formKey, setFormKey] = useState(0);
  const [logRule, setLogRule] = useState<RuleView | undefined>(undefined);
  // 正在切换启停的规则 id，避免重复点击。
  const [toggling, setToggling] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setRules(await listRules());
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : '读取规则失败');
    }
  }, []);

  // 首次进入加载一次，之后定时刷新统计。
  useEffect(() => {
    setLoading(true);
    refresh().finally(() => setLoading(false));
    const timer = window.setInterval(refresh, REFRESH_INTERVAL);
    return () => window.clearInterval(timer);
  }, [refresh]);

  const openCreate = () => {
    setEditing(undefined);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const openEdit = (rule: RuleView) => {
    setEditing(rule);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const handleToggle = async (rule: RuleView, enabled: boolean) => {
    setToggling(rule.id);
    try {
      await setRuleEnabled(rule.id, enabled);
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : '切换失败');
    } finally {
      setToggling(null);
    }
  };

  const handleDelete = async (rule: RuleView) => {
    try {
      await deleteRule(rule.id);
      MessagePlugin.success('规则已删除');
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : '删除失败');
    }
  };

  return (
    <Card
      bordered
      title='转发规则列表'
      actions={
        <Space>
          <Button variant='outline' onClick={() => refresh()}>
            刷新
          </Button>
          <Button theme='primary' onClick={openCreate}>
            添加转发规则
          </Button>
        </Space>
      }
    >
      <Table
        rowKey='id'
        size='small'
        loading={loading}
        data={rules}
        empty='暂无转发规则，点击「添加转发规则」开始配置'
        columns={[
          {
            colKey: 'networks',
            title: '转发类型',
            width: 150,
            cell: ({ row }) => (
              <Space size={4}>
                {row.networks.map((network) => (
                  <Tag key={network} size='small' variant='light'>
                    {network}
                  </Tag>
                ))}
              </Space>
            ),
          },
          { colKey: 'name', title: '名称', width: 140, cell: ({ row }) => row.name || '-' },
          {
            colKey: 'status',
            title: '运行状态',
            width: 120,
            cell: ({ row }) => {
              const view = STATUS_TEXT[row.status];
              const tag = (
                <Tag theme={view.theme} variant='light'>
                  {view.text}
                </Tag>
              );
              // 启动失败时在标签上提示原因，例如端口被占用
              return row.error ? <Tooltip content={row.error}>{tag}</Tooltip> : tag;
            },
          },
          {
            colKey: 'enabled',
            title: '启用',
            width: 80,
            cell: ({ row }) => (
              <Switch
                value={row.enabled}
                loading={toggling === row.id}
                onChange={(value) => handleToggle(row, value)}
              />
            ),
          },
          {
            colKey: 'listen',
            title: '监听',
            width: 170,
            cell: ({ row }) => `${row.listen_addr || '所有地址'} : ${row.listen_ports}`,
          },
          {
            colKey: 'target',
            title: '目标',
            width: 180,
            cell: ({ row }) => `${row.target_host} : ${row.target_port}`,
          },
          {
            colKey: 'traffic',
            title: '上行 / 下行',
            width: 170,
            cell: ({ row }) => `${formatBytes(row.upload_bytes)} / ${formatBytes(row.download_bytes)}`,
          },
          {
            colKey: 'connections',
            title: 'TCP 连接 / UDP 会话',
            width: 160,
            cell: ({ row }) => `${row.tcp_connections} / ${row.udp_sessions}`,
          },
          {
            colKey: 'operation',
            title: '操作',
            fixed: 'right',
            width: 200,
            cell: ({ row }) => (
              <Space size={4}>
                <Button size='small' variant='text' theme='primary' onClick={() => openEdit(row)}>
                  编辑
                </Button>
                <Button size='small' variant='text' onClick={() => setLogRule(row)}>
                  日志
                </Button>
                <Popconfirm content={`确认删除规则「${row.name || row.id}」？`} onConfirm={() => handleDelete(row)}>
                  <Button size='small' variant='text' theme='danger'>
                    删除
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
        rule={editing}
        onClose={() => setFormVisible(false)}
        onSaved={refresh}
      />
      <LogDialog
        visible={Boolean(logRule)}
        ruleId={logRule?.id}
        ruleName={logRule?.name}
        onClose={() => setLogRule(undefined)}
      />
    </Card>
  );
});
