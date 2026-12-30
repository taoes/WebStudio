import { get } from 'utils/request';

/**
 * 总览页接口的类型与调用封装，与服务端 `server/src/api/overview.rs` 的 JSON 结构保持一致。
 */

/** 单个功能模块的计数。 */
export interface ModuleCount {
  /** 模块标识。 */
  key: string;
  /** 模块显示名称。 */
  name: string;
  /** 配置总数。 */
  total: number;
  /** 已启用的配置数。 */
  enabled: number;
  /** 运行中的数量。 */
  running: number;
}

/** 一次系统采样的结果。 */
export interface Sample {
  /** 序号，严格递增，用于增量拉取。 */
  seq: number;
  /** 采样时间，Unix 毫秒。 */
  time_ms: number;
  /** 系统 CPU 使用率，百分比。 */
  cpu_system: number;
  /** 本进程 CPU 使用率，百分比，已按核心数归一化。 */
  cpu_process: number;
  /** 系统已用内存，字节。 */
  mem_used: number;
  /** 系统总内存，字节。 */
  mem_total: number;
  /** 下行速率，字节/秒。 */
  net_down_bps: number;
  /** 上行速率，字节/秒。 */
  net_up_bps: number;
  /** 累计接收字节数。 */
  net_rx_total: number;
  /** 累计发送字节数。 */
  net_tx_total: number;
}

/** 本进程运行信息。 */
export interface ProcessInfo {
  /** 进程 ID。 */
  pid: number;
  /** 启动时间，Unix 秒，0 表示未知。 */
  start_time_secs: number;
  /** 已打开的句柄数（近似）。 */
  open_handles: number;
  /** Tokio 存活任务数，即“协程数”。 */
  runtime_tasks: number;
  /** Tokio 工作线程数。 */
  runtime_workers: number;
  /** 常驻内存，字节。 */
  memory: number;
  /** 虚拟内存，字节。 */
  virtual_memory: number;
  /** CPU 核心数。 */
  cpu_count: number;
  /** 运行环境：host 为真实宿主机，docker 为容器内运行（系统指标口径不同）。 */
  runtime_env: 'host' | 'docker';
}

/** 总览接口的响应。 */
export interface OverviewData {
  /** 各模块计数。 */
  modules: ModuleCount[];
  /** 最新样本。 */
  latest: Sample | null;
  /** 增量样本，按时间从旧到新。 */
  samples: Sample[];
  /** 进程信息。 */
  process: ProcessInfo;
  /** 建议的刷新间隔，毫秒。 */
  interval_ms: number;
  /** 服务端当前时间，Unix 毫秒。 */
  server_time_ms: number;
}

/**
 * 读取总览数据。传入 `since` 时只返回序号大于它的新样本，前端自行拼接历史。
 */
export function getOverview(since?: number): Promise<OverviewData> {
  const query = since === undefined ? '' : `?since=${since}`;
  return get<OverviewData>(`/api/overview${query}`);
}
