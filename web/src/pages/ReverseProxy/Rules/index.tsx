import React, { memo, useCallback, useEffect, useState } from 'react';
import { Alert, Button, Card, MessagePlugin, Popconfirm, Space, Switch, Table, Tag, Tooltip } from 'tdesign-react';
import { AddIcon, FileIcon, FolderIcon, LockOnIcon, SettingIcon, SwapIcon } from 'tdesign-icons-react';
import { deleteRule, listRules, RunStatus, RuleView, setRuleEnabled } from 'services/webservice';
import { useI18n } from 'i18n';
import { formatBytes } from 'pages/PortForward/format';
import GroupDialog from './GroupDialog';
import LogDialog from './LogDialog';
import OrderDialog from './OrderDialog';
import RouteDetail from './RouteDetail';
import RuleForm from './RuleForm';
import Style from './rules.module.less';

/** 列表自动刷新间隔，用于更新流量与请求统计。 */
const REFRESH_INTERVAL = 5000;
/** 分组列最多展示的分组标签数，其余以“+N”提示。 */
const MAX_GROUP_TAGS = 2;

/**
 * Web 服务（反向代理）规则列表页：主表展示名称、监听、端口、协议、分组、域名数量、运行状态、请求数与流量。
 * 域名与后端地址的明细放在行展开的页签中，每条子规则一个页签，可复制、在新标签页打开。
 * 并提供添加、编辑、启停、日志、删除、调整顺序与运行日志。
 * 列表每 5 秒自动刷新一次；操作成功后立即刷新。
 */
export default memo(() => {
  const { t } = useI18n();
  const [rules, setRules] = useState<RuleView[]>([]);
  // 加载配置时发现的问题，非空时在页面顶部提示用户修正 webservice.toml。
  const [warnings, setWarnings] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  // 弹窗状态：编辑的规则、是否显示添加/编辑抽屉、日志弹窗的目标、顺序弹窗、运行日志。
  const [formVisible, setFormVisible] = useState(false);
  const [editing, setEditing] = useState<RuleView | undefined>(undefined);
  const [formKey, setFormKey] = useState(0);
  const [logRule, setLogRule] = useState<RuleView | undefined>(undefined);
  const [allLogsVisible, setAllLogsVisible] = useState(false);
  const [orderVisible, setOrderVisible] = useState(false);
  const [groupsVisible, setGroupsVisible] = useState(false);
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

  /** 顺序保存后直接使用服务端返回的列表，避免再次请求。 */
  const handleOrderSaved = (list: RuleView[]) => setRules(list);

  const totalUpload = rules.reduce((sum, rule) => sum + rule.stats.upload_bytes, 0);
  const totalDownload = rules.reduce((sum, rule) => sum + rule.stats.download_bytes, 0);
  const running = rules.filter((rule) => rule.status === 'running').length;

  return (
    <>
      {warnings.length > 0 && (
        <Alert
          theme='warning'
          message={
            <>
              <div>{t('webservice.toml 存在 {n} 处问题（已跳过，原始内容保留在文件中），请修正后重启服务：', { n: warnings.length })}</div>
              {warnings.map((warning) => (
                <div key={warning}>{warning}</div>
              ))}
            </>
          }
        />
      )}
      <Card
        bordered
        title={t('服务列表')}
        actions={
          <Space>
            <Button icon={<AddIcon />} theme='primary' onClick={openCreate}>
              {t('添加 Web 服务规则')}
            </Button>
            <Button icon={<SwapIcon />} variant='outline' onClick={() => setOrderVisible(true)}>
              {t('调整规则顺序')}
            </Button>
            <Button icon={<FileIcon />} variant='outline' theme='warning' onClick={() => setAllLogsVisible(true)}>
              {t('运行日志')}
            </Button>
            <Button icon={<SettingIcon />} variant='outline' theme='default' onClick={() => MessagePlugin.info(t('暂未实现'))}>
              {t('模块设置')}
            </Button>
            <Button icon={<FolderIcon />} variant='outline' theme='success' onClick={() => setGroupsVisible(true)}>
              {t('分组管理')}
            </Button>
          </Space>
        }
      >
        <div className={Style.summary}>
          <span>
            {t('累计上行')}
            <b className={Style.up}>{formatBytes(totalUpload)}</b>
          </span>
          <span>
            {t('累计下行')}
            <b className={Style.down}>{formatBytes(totalDownload)}</b>
          </span>
          <span>{t('规则 {total} 条，运行中 {running} 条', { total: rules.length, running })}</span>
          <span className={Style.hint}>{t('规则运行统计约每 10 秒保存一次')}</span>
        </div>

        <Table
          rowKey='id'
          size='small'
          loading={loading}
          data={rules}
          empty={t('暂无规则，点击「添加 Web 服务规则」开始配置')}
          expandedRow={(params) => <RouteDetail rule={params.row} />}
          columns={[
            {
              colKey: 'name',
              title: t('名称'),
              width: 150,
              cell: ({ row }) => (
                <div className={Style.nameLine}>
                  {row.ip_filter_mode !== 'disabled' && (
                    <Tooltip content={t('已启用 IP 过滤')}>
                      <LockOnIcon className={Style.lockIcon} />
                    </Tooltip>
                  )}
                  <span className={Style.ruleName}>{row.name || t('未命名规则')}</span>
                </div>
              ),
            },
            {
              colKey: 'listen',
              title: t('监听'),
              width: 120,
              cell: ({ row }) => row.listen_addr || t('所有地址'),
            },
            {
              colKey: 'port',
              title: t('端口'),
              width: 80,
              cell: ({ row }) => <span className={Style.port}>{row.listen_port}</span>,
            },
            {
              colKey: 'protocol',
              title: t('协议'),
              width: 96,
              cell: ({ row }) => <ProtocolCell rule={row} />,
            },
            {
              colKey: 'group',
              title: t('分组'),
              width: 120,
              cell: ({ row }) => <GroupCell rule={row} />,
            },
            {
              colKey: 'domains',
              title: t('域名'),
              width: 130,
              cell: ({ row }) => <DomainCountCell rule={row} />,
            },
            {
              colKey: 'status',
              title: t('运行状态'),
              width: 80,
              cell: ({ row }) => {
                const view = STATUS_VIEW[row.status];
                const tag = (
                  <Tag theme={view.theme} variant='light'>
                    {t(view.text)}
                  </Tag>
                );
                // 启动失败时在标签上提示原因，例如端口被占用。
                return row.error ? <Tooltip content={row.error}>{tag}</Tooltip> : tag;
              },
            },
            {
              colKey: 'enabled',
              title: t('开关'),
              width: 64,
              cell: ({ row }) => (
                <Switch value={row.enabled} loading={toggling === row.id} onChange={(value) => handleToggle(row, value)} />
              ),
            },
            {
              colKey: 'requests',
              title: t('请求数'),
              width: 100,
              cell: ({ row }) => (
                <div className={Style.traffic}>
                  <span>{row.stats.requests}</span>
                  {row.stats.active > 0 && (
                    <span className={Style.hint}>
                      {t('处理中')} {row.stats.active}
                    </span>
                  )}
                </div>
              ),
            },
            {
              colKey: 'traffic',
              title: t('累计流量'),
              width: 130,
              cell: ({ row }) => (
                <div className={Style.traffic}>
                  <span className={Style.up}>↑ {formatBytes(row.stats.upload_bytes)}</span>
                  <span className={Style.down}>↓ {formatBytes(row.stats.download_bytes)}</span>
                </div>
              ),
            },
            {
              colKey: 'operation',
              title: t('操作'),
              fixed: 'right',
              width: 150,
              cell: ({ row }) => (
                <Space size={4}>
                  <Button size='small' variant='text' onClick={() => setLogRule(row)}>
                    {t('日志')}
                  </Button>
                  <Button size='small' variant='text' theme='primary' onClick={() => openEdit(row)}>
                    {t('编辑')}
                  </Button>
                  <Popconfirm
                    content={t('删除规则「{name}」？', { name: row.name || row.id })}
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

        <RuleForm
          key={formKey}
          visible={formVisible}
          rule={editing}
          onClose={() => setFormVisible(false)}
          onSaved={refresh}
        />
        <LogDialog
          visible={Boolean(logRule)}
          mode='rule'
          ruleId={logRule?.id}
          ruleName={logRule?.name}
          onClose={() => setLogRule(undefined)}
        />
        <LogDialog visible={allLogsVisible} mode='all' onClose={() => setAllLogsVisible(false)} />
        {/* 分组变更会改写规则（改名或取消关联），关闭弹窗后重新加载列表；变更时已保存在服务端，无需等待。 */}
        <GroupDialog visible={groupsVisible} onClose={() => setGroupsVisible(false)} onChanged={() => refresh()} />
        <OrderDialog
          visible={orderVisible}
          rules={rules}
          onClose={() => setOrderVisible(false)}
          onSaved={handleOrderSaved}
        />
      </Card>
    </>
  );
});

/** 运行状态的展示文字（键为中文，经 t() 翻译）与标签颜色。 */
const STATUS_VIEW: Record<RunStatus, { text: string; theme: 'success' | 'default' | 'danger' }> = {
  running: { text: '运行中', theme: 'success' },
  stopped: { text: '已停止', theme: 'default' },
  error: { text: '错误', theme: 'danger' },
};

/**
 * 协议列：IPv4 与 IPv6 用不同颜色区分（IPv4 蓝色、IPv6 绿色）。两者都未开启时显示“—”。
 */
function ProtocolCell({ rule }: { rule: RuleView }) {
  if (!rule.listen_ipv4 && !rule.listen_ipv6) {
    return <span className={Style.hint}>—</span>;
  }
  return (
    <Space size={4}>
      {rule.listen_ipv4 && (
        <Tag size='small' variant='light' theme='primary'>
          IPv4
        </Tag>
      )}
      {rule.listen_ipv6 && (
        <Tag size='small' variant='light' theme='success'>
          IPv6
        </Tag>
      )}
    </Space>
  );
}

/**
 * 规则涉及的分组名（子规则与默认规则），去掉空白与重复，保持首次出现的顺序。
 * 停用的子规则仍然引用分组，因此也计入。
 */
function ruleGroups(rule: RuleView): string[] {
  const names = [...rule.sub_rules.map((sub) => sub.group), rule.default_rule.group].map((group) => group.trim());
  return Array.from(new Set(names.filter((name) => name !== '')));
}

/** 分组列：列出规则涉及的分组，无分组时显示“未分组”。 */
function GroupCell({ rule }: { rule: RuleView }) {
  const { t } = useI18n();
  const groups = ruleGroups(rule);
  if (groups.length === 0) {
    return <span className={Style.hint}>{t('未分组')}</span>;
  }
  const shown = groups.slice(0, MAX_GROUP_TAGS);
  const rest = groups.length - shown.length;
  return (
    <Space size={4} breakLine>
      {shown.map((group) => (
        <Tag key={group} size='small' variant='outline'>
          {group}
        </Tag>
      ))}
      {rest > 0 && (
        <Tag size='small' variant='light'>
          +{rest}
        </Tag>
      )}
    </Space>
  );
}

/**
 * 域名数量列：启用的子规则包含的前端域名总数，并附上子规则总条数。
 * 具体域名与后端地址在展开的页签中查看。
 */
function DomainCountCell({ rule }: { rule: RuleView }) {
  const { t } = useI18n();
  const domainCount = rule.sub_rules
    .filter((sub) => sub.enabled)
    .reduce((count, sub) => count + sub.frontend_addrs.length, 0);
  return (
    <div className={Style.domainCount}>
      <Tag size='small' variant='light' theme='primary'>
        {t('{n} 个域名', { n: domainCount })}
      </Tag>
      <span className={Style.hint}>{t('{n} 条子规则', { n: rule.sub_rules.length })}</span>
    </div>
  );
}
