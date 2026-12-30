import React, { useCallback, useEffect, useState } from 'react';
import { Alert, MessagePlugin } from 'tdesign-react';
import { FileServiceState, getState } from 'services/fileservice';
import { useI18n } from 'i18n';

/** 共享目录名称的校验规则：字母、数字、下划线、连字符，1-32 位。 */
export const MOUNT_NAME_PATTERN = /^[A-Za-z0-9_-]{1,32}$/;

/** 用户名的校验规则：字母、数字、点、下划线、连字符，1-32 位。 */
export const USERNAME_PATTERN = /^[A-Za-z0-9._-]{1,32}$/;

/** 每页默认条数与可选条数。 */
export const PAGE_SIZE_OPTIONS = [10, 20, 50];

/**
 * 读取文件服务状态的通用 Hook。
 * 三个页面共用同一个接口，各自只使用需要的部分；增删改后调用 reload 刷新。
 */
export function useFileServiceState() {
  const { t } = useI18n();
  const [state, setState] = useState<FileServiceState | null>(null);
  const [loading, setLoading] = useState(false);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      setState(await getState());
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('读取文件服务配置失败'));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    reload();
  }, [reload]);

  return { state, loading, reload };
}

/**
 * 按关键词过滤、倒序排列并分页。
 * 服务端按创建顺序返回，这里反转为最新的在前；关键词匹配 `keys` 指定的字段（不区分大小写）。
 */
export function useListView<T>(items: T[], keys: (item: T) => string[]) {
  const [keyword, setKeyword] = useState('');
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(PAGE_SIZE_OPTIONS[0]);

  const needle = keyword.trim().toLowerCase();
  const filtered = [...items]
    .reverse()
    .filter((item) => !needle || keys(item).some((value) => value.toLowerCase().includes(needle)));

  // 关键词变化或数据减少时，页码可能越界，这里钳制到有效范围。
  const maxPage = Math.max(1, Math.ceil(filtered.length / pageSize));
  const current = Math.min(page, maxPage);
  const pageData = filtered.slice((current - 1) * pageSize, current * pageSize);

  return {
    keyword,
    setKeyword: (value: string) => {
      setKeyword(value);
      setPage(1);
    },
    pageData,
    pagination: {
      current,
      pageSize,
      total: filtered.length,
      showJumper: true,
      showPageSize: true,
      pageSizeOptions: PAGE_SIZE_OPTIONS,
      onCurrentChange: (value: number) => setPage(value),
      onPageSizeChange: (value: number) => {
        setPageSize(value);
        setPage(1);
      },
    },
  };
}

/** 服务端返回的加载告警（如配置文件里无法解析的条目），非空时在页面顶部提示。 */
export function WarningsAlert({ warnings }: { warnings: string[] }) {
  const { t } = useI18n();
  if (warnings.length === 0) {
    return null;
  }
  return (
    <Alert
      theme='warning'
      style={{ marginBottom: 12 }}
      message={
        <>
          <div>{t('fileservice.toml 存在 {n} 处问题（已跳过，原始内容保留在文件中），请修正后重启服务：', { n: warnings.length })}</div>
          {warnings.map((warning) => (
            <div key={warning}>{warning}</div>
          ))}
        </>
      }
    />
  );
}

/** 表单的一行：左侧标签，右侧控件，可选提示文字位于控件下方。 */
export function Field({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div style={{ display: 'flex', alignItems: 'flex-start', marginBottom: 16 }}>
      <div style={{ width: 120, flexShrink: 0, paddingTop: 6, textAlign: 'right', paddingRight: 16 }}>{label}</div>
      <div style={{ flex: 1, minWidth: 0 }}>
        {children}
        {hint && <div style={{ marginTop: 4, fontSize: 12, color: 'var(--td-text-color-placeholder)' }}>{hint}</div>}
      </div>
    </div>
  );
}
