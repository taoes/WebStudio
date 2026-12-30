import { memo, useEffect, useRef, useState, type ReactNode } from 'react';
import { Alert, Button, Card, Select, Space, Tag } from 'tdesign-react';
import { useI18n } from 'i18n';
import { getOverview, OverviewData, Sample } from 'services/overview';
import { formatBytes, formatDateTime, formatPercent, formatRate, toMbps } from './format';
import TrendChart, { ISeries } from './TrendChart';
import Style from './Overview.module.less';

/**
 * 默认自动刷新间隔，毫秒。服务端仍每 2 秒采样一次，这里拉取的是两次拉取之间累积的新样本，
 * 因此趋势图不丢数据，只是更新频率降低。
 * 刷新间隔只保存在页面内存中，刷新浏览器后恢复默认值，不写入 localStorage。
 */
const DEFAULT_POLL_MS = 15000;
/** 前端保留的样本数，与服务端历史容量（900，约 30 分钟）保持一致。 */
const MAX_SAMPLES = 900;

/**
 * 总览页：顶部为各模块的配置数、启用数与运行数，下方为系统资源与网速趋势，以及服务信息。
 * 数据每 2 秒增量拉取一次（只取上次之后的新样本），点击“暂停刷新”后停止拉取，再次点击恢复。
 */
export default memo(() => {
  const { t } = useI18n();
  const [data, setData] = useState<OverviewData | null>(null);
  const [samples, setSamples] = useState<Sample[]>([]);
  const [paused, setPaused] = useState(false);
  // 当前刷新间隔，仅存于内存中。
  const [pollMs, setPollMs] = useState(DEFAULT_POLL_MS);
  const [error, setError] = useState<string | null>(null);
  // 已拿到的最大样本序号，作为下一次增量拉取的 since。
  const lastSeq = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (paused) {
      return undefined;
    }
    let active = true;
    const load = async () => {
      try {
        const since = lastSeq.current;
        let result = await getOverview(since);
        // 服务重启后序号从 1 重新开始：若最新序号小于已记录的序号，说明历史已经换了，需整段重拉。
        const restarted = since !== undefined && result.latest !== null && result.latest.seq < since;
        if (restarted) {
          result = await getOverview();
        }
        if (!active) {
          return;
        }
        const current = result;
        setData(current);
        setError(null);
        setSamples((prev) => {
          const merged = restarted || since === undefined ? current.samples : [...prev, ...current.samples];
          return merged.slice(-MAX_SAMPLES);
        });
        if (current.latest) {
          lastSeq.current = current.latest.seq;
        }
      } catch (err) {
        if (active) {
          setError(err instanceof Error ? err.message : t('读取总览数据失败'));
        }
      }
    };
    load();
    const timer = window.setInterval(load, pollMs);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [paused, pollMs, t]);

  const latest = data?.latest ?? null;
  const proc = data?.process ?? null;
  const times = samples.map((s) => s.time_ms);
  const moduleMap = new Map((data?.modules ?? []).map((module) => [module.key, module]));
  const down = formatRate(latest?.net_down_bps ?? 0);
  const up = formatRate(latest?.net_up_bps ?? 0);
  const memPercent = latest && latest.mem_total ? (latest.mem_used / latest.mem_total) * 100 : 0;

  // 以下配置放在组件内定义，文字在每次渲染时取得当前语言的译文；语言切换后组件重新渲染即可更新。
  /** 可选的刷新间隔（毫秒）及其显示文字。 */
  const pollOptions = [
    { label: t('2 秒'), value: 2000 },
    { label: t('5 秒'), value: 5000 },
    { label: t('15 秒'), value: 15000 },
    { label: t('30 秒'), value: 30000 },
    { label: t('60 秒'), value: 60000 },
  ];
  /**
   * 顶部模块计数的展示顺序。服务端只返回已实现的模块，未返回的按“未开发”显示。
   * key 与服务端 `api/overview.rs` 中的模块标识一致。
   */
  const moduleList: { key: string; name: string }[] = [
    { key: 'portforward', name: t('端口转发') },
    { key: 'reverseproxy', name: t('反向代理') },
    { key: 'ddns', name: t('动态域名') },
    { key: 'wol', name: t('网络唤醒') },
    { key: 'ipfilter', name: t('IP 过滤') },
    { key: 'ssl', name: t('SSL 证书') },
  ];
  /** 系统资源趋势的曲线配置：CPU 两条线，内存为占用百分比并填充区域。 */
  const cpuSeries = (samples: Sample[]): ISeries[] => [
    { key: 'cpu', label: t('系统CPU使用率'), color: '#3b82f6', values: samples.map((s) => s.cpu_system) },
    { key: 'proc', label: t('进程CPU使用率'), color: '#ef4444', values: samples.map((s) => s.cpu_process) },
    {
      key: 'mem',
      label: t('系统内存占用'),
      color: '#22c55e',
      area: true,
      values: samples.map((s) => (s.mem_total ? (s.mem_used / s.mem_total) * 100 : 0)),
    },
  ];
  /** 网速趋势的曲线配置，单位 Mbps。 */
  const netSeries = (samples: Sample[]): ISeries[] => [
    { key: 'down', label: t('下行速率'), color: '#06b6d4', values: samples.map((s) => toMbps(s.net_down_bps)) },
    { key: 'up', label: t('上行速率'), color: '#a855f7', values: samples.map((s) => toMbps(s.net_up_bps)) },
  ];

  return (
    <div className={Style.page}>
      <div className={Style.toolbar}>
        <Space size={8} align="center">
          <Tag theme={paused ? 'default' : 'success'} variant="light">
            {paused ? t('已暂停') : t('实时刷新')}
          </Tag>
          {error && (
            <Tag theme="danger" variant="light">
              {error}
            </Tag>
          )}
          {data && <span className={Style.muted}>{t('查询时间 {time}', { time: formatDateTime(data.server_time_ms) })}</span>}
        </Space>
        <Space size={8} align="center">
          <Select
            size="small"
            style={{ width: 110 }}
            value={pollMs}
            options={pollOptions}
            onChange={(value) => setPollMs(Number(value))}
          />
          <Button size="small" variant="outline" onClick={() => setPaused((value) => !value)}>
            {paused ? t('继续刷新') : t('暂停刷新')}
          </Button>
        </Space>
      </div>

      {proc && proc.runtime_env === 'docker' && (
        <Alert
          theme="warning"
          message={t('当前运行在容器中：CPU 与内存通常是宿主机整机的数据，网卡只包含容器自身的网络，与宿主机口径不同。')}
        />
      )}

      <div className={Style.moduleGrid}>
        {moduleList.map((item) => {
          const module = moduleMap.get(item.key);
          return (
            <div key={item.key} className={Style.moduleCard}>
              <div className={Style.moduleName}>{item.name}</div>
              {module ? (
                <>
                  <div className={Style.moduleTotal}>{module.total}</div>
                  <div className={Style.moduleSub}>
                    {t('启用 {enabled} · 运行 {running}', { enabled: module.enabled, running: module.running })}
                  </div>
                </>
              ) : (
                <>
                  <div className={Style.moduleTotalMuted}>—</div>
                  <Tag variant="light" size="small">
                    {t('未开发')}
                  </Tag>
                </>
              )}
            </div>
          );
        })}
      </div>

      <div className={Style.halfRow}>
      <Card headerBordered title={t('系统资源')}>
        <div className={Style.statRow}>
          <Stat label={t('系统CPU使用率')} value={formatPercent(latest?.cpu_system ?? 0)} unit="%" />
          <Stat
            label={t('系统内存占用')}
            value={`${formatBytes(latest?.mem_used ?? 0)} / ${formatBytes(latest?.mem_total ?? 0)}`}
            sub={`${formatPercent(memPercent)}%`}
          />
          <Stat label={t('进程CPU使用率')} value={formatPercent(latest?.cpu_process ?? 0)} unit="%" />
        </div>
        <TrendChart times={times} series={cpuSeries(samples)} yMax={100} yFormat={(v) => `${v.toFixed(0)} %`} />
      </Card>

      <Card headerBordered title={t('网络')}>
        <div className={Style.statRow}>
          <Stat label={t('下行速率')} value={down.value} unit="KB/s" sub={down.sub} tone="cyan" icon="↓" />
          <Stat label={t('上行速率')} value={up.value} unit="KB/s" sub={up.sub} tone="purple" icon="↑" />
          <Stat label={t('接收总量')} value={formatBytes(latest?.net_rx_total ?? 0)} tone="cyan" icon="↓" />
          <Stat label={t('发送总量')} value={formatBytes(latest?.net_tx_total ?? 0)} icon="↑" />
        </div>
        <TrendChart times={times} series={netSeries(samples)} yFormat={(v) => `${v.toFixed(2)} Mbps`} />
      </Card>
      </div>

      <Card headerBordered title={t('服务信息')}>
        <div className={Style.infoGrid}>
          <Info label={t('进程启动时间')} value={proc && proc.start_time_secs ? formatDateTime(proc.start_time_secs * 1000) : '—'} />
          <Info label={t('查询时间')} value={data ? formatDateTime(data.server_time_ms) : '—'} />
          <Info label={t('进程 PID')} value={proc ? String(proc.pid) : '—'} />
          <Info label={t('进程已打开句柄数')} value={proc ? String(proc.open_handles) : '—'} />
          <Info label={t('协程数（异步任务）')} value={proc ? String(proc.runtime_tasks) : '—'} />
          <Info label={t('进程占用内存')} value={proc ? formatBytes(proc.memory) : '—'} />
          <Info label={t('工作线程数')} value={proc ? String(proc.runtime_workers) : '—'} />
          <Info label={t('虚拟内存')} value={proc ? formatBytes(proc.virtual_memory) : '—'} />
        </div>
        <div className={Style.note}>
          {t('本服务使用 Rust 编写，没有 Go 的 GC 与堆指标，因此“GC 次数 / 堆占用”改为展示工作线程数与虚拟内存。')}
        </div>
      </Card>
    </div>
  );
});

/** 统计卡片：标题、主数值、单位与副文字；tone 决定主数值颜色，icon 为方向标记。 */
function Stat({
  label,
  value,
  unit,
  sub,
  tone,
  icon,
}: {
  label: string;
  value: string;
  unit?: string;
  sub?: string;
  tone?: 'cyan' | 'purple';
  icon?: string;
}) {
  return (
    <div className={Style.stat}>
      <div className={Style.statLabel}>
        {icon && <span className={Style.statIcon}>{icon}</span>}
        {label}
      </div>
      <div className={`${Style.statValue} ${tone ? Style[tone] : ''}`}>
        {value}
        {unit && <span className={Style.statUnit}>{unit}</span>}
        {sub && <span className={Style.statSub}>{sub}</span>}
      </div>
    </div>
  );
}

/** 服务信息的一行：左侧标签，右侧值。 */
function Info({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className={Style.infoRow}>
      <span className={Style.infoLabel}>{label}</span>
      <span className={Style.infoValue}>{value}</span>
    </div>
  );
}
