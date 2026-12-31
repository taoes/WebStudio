import React, { memo, useCallback, useEffect, useState } from 'react';
import { Alert, Button, Card, MessagePlugin, Popconfirm, Space, Switch, Table, Tag, Tooltip } from 'tdesign-react';
import { deleteRule, listRules, RuleView, setRuleEnabled } from 'services/portforward';
import { useI18n } from 'i18n';
import { formatBytes, STATUS_TEXT } from '../format';
import LogDialog from './LogDialog';
import RuleForm from './RuleForm';
import Style from './rules.module.less';
import { AddIcon, RefreshIcon } from 'tdesign-icons-react';
import AddressLink, { currentHost, httpUrl } from 'components/AddressLink';

/** 监听地址是否为通配地址（空、0.0.0.0、::），通配时服务可通过任意本机地址访问。 */
const isWildcardAddr = (addr: string): boolean => ['', '0.0.0.0', '::', '[::]'].includes(addr.trim());

/** 监听端口文本中的第一个端口，如 "8080"、"8080,8081" 取 8080，"8000-8010" 取 8000。无法识别时返回空串。 */
const firstPort = (ports: string): string => /\d+/.exec(ports)?.[0] ?? '';

/** 列表自动刷新间隔，用于更新流量与连接数。 */
const REFRESH_INTERVAL = 5000;

/**
 * 转发规则列表页：展示规则配置、运行状态与实时统计，并提供新增、编辑、启停、日志与删除。
 * 列表每 5 秒自动刷新一次；操作成功后立即刷新。
 */
export default memo(() => {
  const { t } = useI18n();
  const [rules, setRules] = useState<RuleView[]>([]);
  // 加载配置时发现的问题，非空时在页面顶部提示用户修正 portforward.toml。
  const [warnings, setWarnings] = useState<string[]>([]);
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
      const result = await listRules();
      setRules(result.list);
      setWarnings(result.warnings);
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('读取规则失败'));
    }
  }, [t]);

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
      MessagePlugin.error(err instanceof Error ? err.message : t('切换失败'));
    } finally {
      setToggling(null);
    }
  };

  const handleDelete = async (rule: RuleView) => {
    try {
      await deleteRule(rule.id);
      MessagePlugin.success(t('规则已删除'));
      await refresh();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('删除失败'));
    }
  };

  return (
    <>
    {warnings.length > 0 && (
      <Alert
        theme="warning"
        message={
          <>
            <div>{t('portforward.toml 存在 {n} 处问题（已跳过，原始内容保留在文件中），请修正后重启服务：', { n: warnings.length })}</div>
            {warnings.map((warning) => (
              <div key={warning}>{warning}</div>
            ))}
          </>
        }
      />
    )}
    <Card
      bordered
      title={t('转发规则列表')}
      actions={
        <Space>
          <Button icon={<RefreshIcon />} variant='outline' onClick={() => refresh()}>
            {t('刷新')}
          </Button>
          <Button icon={<AddIcon />} theme='primary' onClick={openCreate}>
            {t('添加转发规则')}
          </Button>
        </Space>
      }
    >
      <div className={Style.summary}>
        <span>
          {t('累计上行')}<b className={Style.up}>{formatBytes(rules.reduce((sum, rule) => sum + rule.upload_bytes, 0))}</b>
        </span>
        <span>
          {t('累计下行')}<b className={Style.down}>{formatBytes(rules.reduce((sum, rule) => sum + rule.download_bytes, 0))}</b>
        </span>
        <span>
          {t('规则 {total} 条，运行中 {running} 条', { total: rules.length, running: rules.filter((rule) => rule.status === 'running').length })}
        </span>
        <span className={Style.hint}>{t('流量约每 10 秒保存一次，重启后保留')}</span>
      </div>
      <Table
        rowKey='id'
        size='small'
        loading={loading}
        data={rules}
        empty={t('暂无转发规则，点击「添加转发规则」开始配置')}
        columns={[
          {
            colKey: 'networks',
            title: t('转发类型'),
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
          { colKey: 'name', title: t('名称'), width: 140, cell: ({ row }) => row.name || '-' },
          {
            colKey: 'status',
            title: t('运行状态'),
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
            title: t('启用'),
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
            title: t('监听'),
            width: 170,
            cell: ({ row }) => {
              const text = `${row.listen_addr || t('所有地址')} : ${row.listen_ports}`;
              const port = firstPort(row.listen_ports);
              // 通配监听地址的访问主机取当前管理页面的主机名，具体地址则使用监听地址本身。
              const host = isWildcardAddr(row.listen_addr) ? currentHost() : row.listen_addr.trim();
              return (
                <AddressLink
                  text={text}
                  copyValue={port ? `${host}:${port}` : text}
                  href={port ? httpUrl(host, port) : undefined}
                />
              );
            },
          },
          {
            colKey: 'target',
            title: t('目标'),
            width: 180,
            cell: ({ row }) => {
              const host = row.target_host.trim();
              const port = row.target_port.trim();
              return (
                <AddressLink
                  text={`${row.target_host} : ${row.target_port}`}
                  copyValue={host && port ? `${host}:${port}` : undefined}
                  href={host && port ? httpUrl(host, port) : undefined}
                />
              );
            },
          },
          {
            colKey: 'traffic',
            title: t('累计流量'),
            width: 150,
            cell: ({ row }) => (
              <div className={Style.traffic}>
                <span className={Style.up}>↑ {formatBytes(row.upload_bytes)}</span>
                <span className={Style.down}>↓ {formatBytes(row.download_bytes)}</span>
              </div>
            ),
          },
          {
            colKey: 'connections',
            title: t('当前连接'),
            width: 170,
            cell: ({ row }) => (
              <Space size={4}>
                <Tag size="small" variant="light" theme={row.tcp_connections > 0 ? 'primary' : 'default'}>
                  TCP {row.tcp_connections}
                </Tag>
                <Tag size="small" variant="light" theme={row.udp_sessions > 0 ? 'warning' : 'default'}>
                  UDP {row.udp_sessions}
                </Tag>
              </Space>
            ),
          },
          {
            colKey: 'operation',
            title: t('操作'),
            fixed: 'right',
            width: 200,
            cell: ({ row }) => (
              <Space size={4}>
                <Button size='small' variant='text' theme='primary' onClick={() => openEdit(row)}>
                  {t('编辑')}
                </Button>
                <Button size='small' variant='text' onClick={() => setLogRule(row)}>
                  {t('日志')}
                </Button>
                <Popconfirm content={t('确认删除规则「{name}」？', { name: row.name || row.id })} onConfirm={() => handleDelete(row)}>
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
    </>
  );
});
