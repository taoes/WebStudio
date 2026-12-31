import { memo, ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Alert, Button, Card, Input, PrimaryTableCol, Radio, Select, Space, Tag, TableRowData } from 'tdesign-react';
import CompactTable from 'components/CompactTable';
import { AccessLog, listRuleLogs, listRules, RuleView } from 'services/portforward';
import { getTaskLogs, listTasks, SyncLog } from 'services/ddns';
import { t, useI18n } from 'i18n';
import { formatBytes, formatTime, LOG_RESULT_TEXT } from 'pages/PortForward/format';
import { formatUnix, getLogTriggerText, getRecordStateText, getWebhookStateText } from 'pages/DDNS/format';
import Style from './index.module.less';

/** 页面自动刷新间隔，与各功能页保持一致。 */
const REFRESH_INTERVAL = 5000;

/** 每页条数可选项。 */
const PAGE_SIZE_OPTIONS = [10, 20, 50, 100];

/**
 * 页面底部与标题区占用的像素高度。表格高度 = 视口剩余高度减去此值与区块内其余部分的高度。
 * 同一时间只展示一类日志，因此表格可以占满剩余屏幕。
 */
const PAGE_RESERVED_HEIGHT = 120;

/** 单个日志区块内，标题、关键词栏与分页栏占用的像素高度。 */
const SECTION_RESERVED_HEIGHT = 150;

/** 表格的最小高度，窗口很矮时仍保证能看到几行。 */
const MIN_TABLE_HEIGHT = 240;

/** 日志类型筛选：端口转发访问日志或动态域名同步日志，每次只展示一类。 */
type LogType = 'portforward' | 'ddns';

/** 端口转发访问日志的一行，带唯一 key 供表格使用。 */
type PortRow = AccessLog & { key: string };

/** 动态域名同步日志的一行，额外带上所属任务的名称。 */
type DdnsRow = SyncLog & { key: string; taskName: string };

/** 按时间倒序（最新在前）返回新数组，不修改入参。 */
function newestFirst<T extends { time: number }>(rows: T[]): T[] {
  return [...rows].sort((a, b) => b.time - a.time);
}

/** 端口转发访问日志参与关键词匹配的文本。 */
function portSearchText(row: PortRow): string {
  return [
    formatTime(row.time),
    row.protocol,
    row.client,
    row.target,
    formatBytes(row.upload),
    formatBytes(row.download),
    String(row.duration_ms),
    LOG_RESULT_TEXT[row.result],
  ].join(' ');
}

/** 动态域名同步日志参与关键词匹配的文本。 */
function ddnsSearchText(row: DdnsRow): string {
  const recordStates = getRecordStateText();
  const records = row.records.map((record) => `${record.record_type} ${record.fqdn} ${record.value} ${recordStates[record.state].text}`);
  return [
    row.taskName,
    formatUnix(row.time),
    getLogTriggerText()[row.trigger].text,
    row.ipv4,
    row.ipv6,
    ...records,
    row.error,
    getWebhookStateText()[row.webhook_state]?.text ?? '',
  ].join(' ');
}

/**
 * 端口转发访问日志的列定义。列标题在调用时翻译，因此写成函数，由组件在渲染时调用。
 */
function getPortColumns(): PrimaryTableCol<PortRow>[] {
  return [
    // 地址列给定宽度且不换行：列过窄时表格横向滚动，而不是让每行变高。
    { colKey: 'time', title: t('时间'), width: 190, cell: ({ row }) => <span className={Style.nowrap}>{formatTime(row.time)}</span> },
    { colKey: 'protocol', title: t('协议'), width: 64 },
    { colKey: 'client', title: t('客户端'), width: 170, cell: ({ row }) => <span className={`${Style.mono} ${Style.nowrap}`}>{row.client}</span> },
    { colKey: 'target', title: t('目标'), width: 170, cell: ({ row }) => <span className={`${Style.mono} ${Style.nowrap}`}>{row.target}</span> },
    { colKey: 'upload', title: t('上行'), width: 84, cell: ({ row }) => <span className={Style.nowrap}>{formatBytes(row.upload)}</span> },
    { colKey: 'download', title: t('下行'), width: 84, cell: ({ row }) => <span className={Style.nowrap}>{formatBytes(row.download)}</span> },
    { colKey: 'duration_ms', title: t('耗时(ms)'), width: 84 },
    { colKey: 'result', title: t('结果'), width: 84, cell: ({ row }) => <span className={Style.nowrap}>{LOG_RESULT_TEXT[row.result]}</span> },
  ];
}

/**
 * 动态域名同步日志的列定义。列标题与状态文字在调用时翻译，因此写成函数，由组件在渲染时调用。
 */
function getDdnsColumns(): PrimaryTableCol<DdnsRow>[] {
  const triggerText = getLogTriggerText();
  const recordStates = getRecordStateText();
  const webhookText = getWebhookStateText();
  return [
    { colKey: 'time', title: t('时间'), width: 190, cell: ({ row }) => <span className={Style.nowrap}>{formatUnix(row.time)}</span> },
    { colKey: 'taskName', title: t('任务'), width: 140 },
    {
      colKey: 'trigger',
      title: t('来源'),
      width: 100,
      cell: ({ row }) => (
        <Tag theme={triggerText[row.trigger].theme} variant="light">
          {triggerText[row.trigger].text}
        </Tag>
      ),
    },
    {
      colKey: 'ip',
      title: t('获取到的 IP'),
      width: 180,
      cell: ({ row }) => (
        <div className={Style.mono}>
          {row.ipv4 && <div>{t('IPv4：')}{row.ipv4}</div>}
          {row.ipv6 && <div>{t('IPv6：')}{row.ipv6}</div>}
          {!row.ipv4 && !row.ipv6 && '—'}
        </div>
      ),
    },
    {
      colKey: 'records',
      title: t('域名结果'),
      cell: ({ row }) =>
        row.records.length === 0 ? (
          '—'
        ) : (
          <div>
            {row.records.map((record) => (
              <div key={`${record.fqdn}-${record.record_type}`}>
                <Tag size="small" variant="light">
                  {record.record_type}
                </Tag>{' '}
                {record.fqdn}{' '}
                <Tag size="small" theme={recordStates[record.state].theme} variant="light">
                  {recordStates[record.state].text}
                </Tag>{' '}
                <span className={Style.mono}>{record.value}</span>
              </div>
            ))}
          </div>
        ),
    },
    {
      colKey: 'error',
      title: t('错误'),
      cell: ({ row }) => (row.error ? <span className={Style.errorText}>{row.error}</span> : '—'),
    },
    {
      colKey: 'webhook',
      title: 'Webhook',
      width: 110,
      cell: ({ row }) => {
        const state = webhookText[row.webhook_state];
        return state ? (
          <Tag theme={state.theme} variant="light">
            {state.text}
          </Tag>
        ) : (
          '—'
        );
      },
    },
  ];
}

/** 日志表格的属性。 */
interface LogTableProps<T extends TableRowData> {
  /** 全部日志，已按时间倒序排列。 */
  rows: T[];
  /** 表格列。 */
  columns: PrimaryTableCol<T>[];
  /** 生成参与关键词匹配的文本。 */
  searchText: (row: T) => string;
  /** 表格最大高度（像素）：行数少时按内容收缩，行数多时在此高度内滚动。 */
  height: number;
  /** 没有数据时的提示。 */
  emptyText: string;
  /** 放在关键词栏同一行、位于关键词框之前的额外控件，例如转发规则下拉框。 */
  toolbarExtra?: ReactNode;
}

/**
 * 带关键词过滤与分页的日志表格。
 * 过滤、分页都在前端完成：数据已全部取回，切换关键词或每页条数时不再请求接口。
 * 调用方应为不同的数据源设置不同的 key，切换数据源时分页自动回到第一页。
 */
function LogTable<T extends TableRowData>({ rows, columns, searchText, height, emptyText, toolbarExtra }: LogTableProps<T>) {
  const { t } = useI18n();
  const [keyword, setKeyword] = useState('');
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);

  const matched = useMemo(() => {
    const needle = keyword.trim().toLowerCase();
    return needle ? rows.filter((row) => searchText(row).toLowerCase().includes(needle)) : rows;
  }, [rows, keyword, searchText]);

  // 数据变少（例如关键词过滤后或刷新后）时，页码夹到最后一页，避免显示空页。
  const pageCount = Math.max(1, Math.ceil(matched.length / pageSize));
  const current = Math.min(page, pageCount);
  const pageRows = useMemo(() => matched.slice((current - 1) * pageSize, current * pageSize), [matched, current, pageSize]);

  return (
    <>
      <div className={Style.tableToolbar}>
        {toolbarExtra}
        <Input
          clearable
          placeholder={t('关键词过滤，例如地址、结果、错误')}
          value={keyword}
          style={{ width: 300 }}
          onChange={(value) => {
            setKeyword(String(value));
            setPage(1);
          }}
        />
        <span className={Style.hintText}>
          {t('匹配 {matched} / {total} 条', { matched: matched.length, total: rows.length })}
        </span>
      </div>
      <div className={Style.mini}>
      <CompactTable
        rowKey="key"
        size="small"
        // 用 maxHeight 而不是 height：固定高度会把少量行拉伸到整个表格高度，行高失真。
        maxHeight={height}
        data={pageRows}
        columns={columns}
        empty={emptyText}
        pagination={{
          current,
          pageSize,
          total: matched.length,
          pageSizeOptions: PAGE_SIZE_OPTIONS,
          showJumper: true,
          showPageSize: true,
          onCurrentChange: (value: number) => setPage(value),
          onPageSizeChange: (size: number) => {
            setPageSize(size);
            setPage(1);
          },
        }}
      />
      </div>
    </>
  );
}

/** 端口转发区块的属性。 */
interface PortSectionProps {
  /** 全部转发规则。 */
  rules: RuleView[];
  /** 当前选中的规则 id，无规则时为空字符串。 */
  ruleId: string;
  /** 切换规则时调用。 */
  onRuleChange: (id: string) => void;
  /** 当前规则的访问日志，已按时间倒序排列。 */
  rows: PortRow[];
  /** 表格高度。 */
  height: number;
}

/** 端口转发访问日志区块：顶部下拉选择转发规则，下方为该规则的日志表。 */
function PortSection({ rules, ruleId, onRuleChange, rows, height }: PortSectionProps) {
  const { t } = useI18n();
  const hasRules = rules.length > 0;
  return (
    <>
      <div className={Style.sectionHeader}>
        <span className={Style.sectionTitle}>{t('端口转发 · 访问日志')}</span>
      </div>
      <LogTable<PortRow>
        key={ruleId}
        rows={rows}
        columns={getPortColumns()}
        searchText={portSearchText}
        height={height}
        emptyText={hasRules ? t('暂无访问记录') : t('尚未配置端口转发规则')}
        toolbarExtra={
          <Space size={8} align="center">
            <span className={Style.filterLabel}>{t('转发规则')}</span>
            <Select
              className={Style.ruleSelect}
              value={ruleId || undefined}
              placeholder={hasRules ? t('请选择转发规则') : t('暂无转发规则')}
              disabled={!hasRules}
              options={rules.map((rule) => ({ label: rule.name || rule.id, value: rule.id }))}
              onChange={(value) => onRuleChange(String(value))}
            />
          </Space>
        }
      />
    </>
  );
}

/**
 * 程序日志页：按“日志类型”筛选，每次展示端口转发访问日志或动态域名同步日志之一。
 * - 端口转发：顶部下拉选择转发规则，默认第一条；没有规则时给出提示；
 * - 动态域名：所有任务的同步日志合并为一张表，并显示所属任务；
 * - 表格按时间倒序，支持关键词过滤与分页，高度随窗口自动占满剩余空间。
 * 页面每 5 秒刷新一次。
 */
export default memo(() => {
  const { t } = useI18n();
  const [logType, setLogType] = useState<LogType>('portforward');
  const [ruleId, setRuleId] = useState('');
  const [rules, setRules] = useState<RuleView[]>([]);
  const [portState, setPortState] = useState<{ ruleId: string; logs: AccessLog[] }>({ ruleId: '', logs: [] });
  const [ddnsLogs, setDdnsLogs] = useState<DdnsRow[]>([]);
  const [loadError, setLoadError] = useState('');
  const [loading, setLoading] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [ruleResult, taskResult] = await Promise.all([listRules(), listTasks()]);
      // 选中的规则已被删除或尚未选择时，回退到第一条；没有规则时为空。
      const effectiveId = ruleResult.list.find((rule) => rule.id === ruleId)?.id ?? ruleResult.list[0]?.id ?? '';
      setRules(ruleResult.list);
      setRuleId(effectiveId);

      const errors: string[] = [];
      let portLogs: AccessLog[] = [];
      if (effectiveId) {
        try {
          portLogs = await listRuleLogs(effectiveId);
        } catch (err) {
          errors.push(err instanceof Error ? err.message : t('读取访问日志失败'));
        }
      }
      setPortState({ ruleId: effectiveId, logs: portLogs });

      const taskResults = await Promise.all(
        taskResult.list.map(async (task) => {
          try {
            return { task, logs: await getTaskLogs(task.id), error: '' };
          } catch (err) {
            return { task, logs: [] as SyncLog[], error: err instanceof Error ? err.message : t('读取同步日志失败') };
          }
        }),
      );
      taskResults
        .filter((result) => result.error)
        .forEach((result) => errors.push(t('{name}：{error}', { name: result.task.name || result.task.id, error: result.error })));
      const rows = taskResults.flatMap(({ task, logs }) =>
        logs.map((log, index) => ({
          ...log,
          key: `${task.id}-${log.time}-${index}`,
          taskName: task.name || task.id,
        })),
      );
      setDdnsLogs(newestFirst(rows));
      setLoadError(errors.join(t('；')));
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : t('读取日志失败'));
    } finally {
      setLoading(false);
    }
  }, [ruleId, t]);

  useEffect(() => {
    load();
    const timer = window.setInterval(load, REFRESH_INTERVAL);
    return () => window.clearInterval(timer);
  }, [load]);

  // 表格高度：视口高度减去页面上方已占用的高度，同一时间只展示一个表格，因此占满剩余空间。
  const [viewportHeight, setViewportHeight] = useState(() => window.innerHeight);
  const [anchorTop, setAnchorTop] = useState(0);
  const anchorRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const onResize = () => setViewportHeight(window.innerHeight);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
  useLayoutEffect(() => {
    const top = anchorRef.current?.getBoundingClientRect().top ?? 0;
    setAnchorTop(top + window.scrollY);
  });

  const showPortforward = logType === 'portforward';
  const showDdns = logType === 'ddns';
  const tableHeight = Math.max(MIN_TABLE_HEIGHT, viewportHeight - anchorTop - PAGE_RESERVED_HEIGHT - SECTION_RESERVED_HEIGHT);

  const portRows = useMemo(
    () => newestFirst(portState.logs.map((log, index) => ({ ...log, key: `${log.time}-${log.client}-${index}` }))),
    [portState.logs],
  );
  // 切换规则后、新数据返回前，不展示旧规则的日志。
  const shownPortRows = portState.ruleId === ruleId ? portRows : [];

  return (
    <div ref={anchorRef}>
      <Card
        title={t('程序日志')}
        bordered
        actions={
          <Button size="small" variant="outline" loading={loading} onClick={load}>
            {t('刷新')}
          </Button>
        }
      >
        <div className={Style.filterBar}>
          <span className={Style.filterLabel}>{t('日志类型')}</span>
          <Radio.Group variant="default-filled" value={logType} onChange={(value) => setLogType(value as LogType)}>
            <Radio.Button value="portforward">{t('端口转发访问日志')}</Radio.Button>
            <Radio.Button value="ddns">{t('动态域名同步日志')}</Radio.Button>
          </Radio.Group>
        </div>

        {loadError && <Alert theme="error" message={loadError} />}

        {showPortforward && (
          <section className={Style.section}>
            <PortSection
              rules={rules}
              ruleId={ruleId}
              onRuleChange={setRuleId}
              rows={shownPortRows}
              height={tableHeight}
            />
          </section>
        )}

        {showDdns && (
          <section className={Style.section}>
            <div className={Style.sectionHeader}>
              <span className={Style.sectionTitle}>{t('动态域名 · 同步日志')}</span>
            </div>
            <LogTable<DdnsRow>
              key="ddns"
              rows={ddnsLogs}
              columns={getDdnsColumns()}
              searchText={ddnsSearchText}
              height={tableHeight}
              emptyText={t('尚未配置动态域名任务，或暂无同步记录')}
            />
          </section>
        )}
      </Card>
    </div>
  );
});
