import React from 'react';
import { Table, TableProps, TableRowData } from 'tdesign-react';
import Style from './index.module.less';

/**
 * 紧凑表格：在 size="small" 的基础上收紧单元格的上下内边距，并使用 12px 字号，
 * 用于日志等信息密集的表格。样式由外层容器作用于单元格，其余属性原样透传给 Table。
 * 保留泛型，使列的 cell 回调中的行类型与 data 一致。
 */
export default function CompactTable<T extends TableRowData>(props: TableProps<T>) {
  return (
    <div className={Style.wrap}>
      <Table size='small' {...props}  bordered hover resizable />
    </div>
  );
}
