import { useEffect, useMemo, useRef, useState } from 'react';
import { useI18n } from 'i18n';
import Style from './Overview.module.less';

/** 趋势图的一条曲线。 */
export interface ISeries {
  /** 唯一标识，用作 React key。 */
  key: string;
  /** 图例文字。 */
  label: string;
  /** 曲线颜色。 */
  color: string;
  /** 与 times 一一对应的数值。 */
  values: number[];
  /** 是否填充曲线下方的区域（如内存占用）。 */
  area?: boolean;
}

interface ITrendChartProps {
  /** 每个采样点的时间，Unix 毫秒，按从旧到新排列。 */
  times: number[];
  /** 要绘制的曲线。 */
  series: ISeries[];
  /** 纵轴上限。缺省时根据数据自动取整。 */
  yMax?: number;
  /** 纵轴刻度的格式化函数。 */
  yFormat: (value: number) => string;
  /** 图的高度，像素。 */
  height?: number;
}

/** 容器宽度尚未测得时使用的宽度，像素。 */
const FALLBACK_WIDTH = 480;
/** 左侧留给纵轴刻度文字的宽度，像素。 */
const MARGIN_LEFT = 52;
/** 右侧留白，像素。 */
const MARGIN_RIGHT = 12;
/** 顶部留白，像素。 */
const MARGIN_TOP = 10;
/** 底部留给横轴时间文字的高度，像素。 */
const MARGIN_BOTTOM = 26;
/** 横轴最多显示的时间刻度数。 */
const X_TICKS = 5;
/** 纵轴刻度分段数。 */
const Y_STEPS = 4;

/**
 * 根据数据最大值取一个便于阅读的纵轴上限（1、2、2.5、5、10 的整数倍）。
 * 数据全为 0 或为空时返回 1，避免除零。
 */
export function niceMax(value: number): number {
  if (!(value > 0)) {
    return 1;
  }
  const raw = value * 1.1;
  const exponent = 10 ** Math.floor(Math.log10(raw));
  const fraction = raw / exponent;
  let nice = 10;
  if (fraction <= 1) {
    nice = 1;
  } else if (fraction <= 2) {
    nice = 2;
  } else if (fraction <= 2.5) {
    nice = 2.5;
  } else if (fraction <= 5) {
    nice = 5;
  }
  return nice * exponent;
}

/**
 * 轻量的 SVG 折线趋势图，只用于总览页，不引入第三方图表库。
 * 图表宽度跟随容器实际宽度（ResizeObserver 监听），高度固定为 `height` 像素，
 * 因此文字大小与容器宽度无关，两列布局下各自占一半也能正常显示。
 * 横轴按时间等比例排列，纵轴从 0 开始；数值超出上限时截断到顶部。
 */
export default function TrendChart({ times, series, yMax, yFormat, height = 200 }: ITrendChartProps) {
  const { t } = useI18n();
  const containerRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(FALLBACK_WIDTH);

  // 监听容器宽度变化，保证图表宽度与容器一致。
  useEffect(() => {
    const element = containerRef.current;
    if (!element) {
      return undefined;
    }
    const measure = () => setWidth(Math.max(element.clientWidth, 1));
    measure();
    if (typeof ResizeObserver === 'undefined') {
      window.addEventListener('resize', measure);
      return () => window.removeEventListener('resize', measure);
    }
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const layout = useMemo(() => {
    const plotWidth = width - MARGIN_LEFT - MARGIN_RIGHT;
    const plotHeight = height - MARGIN_TOP - MARGIN_BOTTOM;
    const peak = Math.max(0, ...series.flatMap((item) => item.values));
    const max = yMax ?? niceMax(peak);
    const start = times[0] ?? 0;
    const span = Math.max((times[times.length - 1] ?? 0) - start, 1);
    const x = (time: number) => MARGIN_LEFT + ((time - start) / span) * plotWidth;
    const y = (value: number) => {
      const clamped = Math.min(Math.max(value, 0), max);
      return MARGIN_TOP + plotHeight - (clamped / max) * plotHeight;
    };
    const baseline = MARGIN_TOP + plotHeight;

    const lines = series.map((item) => {
      const points = times.map((time, index) => `${x(time).toFixed(1)},${y(item.values[index] ?? 0).toFixed(1)}`);
      const area =
        item.area && points.length > 0
          ? `${points[0].split(',')[0]},${baseline} ${points.join(' ')} ${points[points.length - 1].split(',')[0]},${baseline}`
          : '';
      return { key: item.key, color: item.color, points: points.join(' '), area };
    });

    const yTicks = Array.from({ length: Y_STEPS + 1 }, (_, step) => {
      const value = (max * step) / Y_STEPS;
      return { value, y: y(value) };
    });

    const count = Math.min(X_TICKS, times.length);
    const xIndexes = Array.from({ length: count }, (_, step) =>
      Math.round((step * (times.length - 1)) / Math.max(count - 1, 1)),
    );
    const xTicks = [...new Set(xIndexes)].map((index) => ({
      x: x(times[index]),
      label: new Date(times[index]).toLocaleTimeString('zh-CN', { hour12: false }),
    }));

    return { lines, yTicks, xTicks, baseline };
  }, [times, series, yMax, height, width]);

  return (
    <div ref={containerRef} className={Style.chart}>
      {times.length === 0 ? (
        <div className={Style.chartEmpty} style={{ height }}>
          {t('采集中，稍后显示趋势')}
        </div>
      ) : (
        <>
          <div className={Style.legend}>
            {series.map((item) => (
              <span key={item.key} className={Style.legendItem}>
                <i style={{ background: item.color }} />
                {item.label}
              </span>
            ))}
          </div>
          <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} className={Style.svg} role="img" aria-label={t('趋势图')}>
            {layout.yTicks.map((tick) => (
              <g key={tick.y}>
                <line x1={MARGIN_LEFT} x2={width - MARGIN_RIGHT} y1={tick.y} y2={tick.y} className={Style.grid} />
                <text x={MARGIN_LEFT - 6} y={tick.y + 4} className={Style.axisY}>
                  {yFormat(tick.value)}
                </text>
              </g>
            ))}
            {layout.lines.map((line) =>
              line.area ? <polygon key={`${line.key}-area`} points={line.area} fill={line.color} className={Style.area} /> : null,
            )}
            {layout.lines.map((line) => (
              <polyline key={line.key} points={line.points} fill="none" stroke={line.color} strokeWidth={1.5} />
            ))}
            {layout.xTicks.map((tick) => (
              <text key={tick.x} x={tick.x} y={layout.baseline + 16} textAnchor="middle" className={Style.axisX}>
                {tick.label}
              </text>
            ))}
          </svg>
        </>
      )}
    </div>
  );
}
