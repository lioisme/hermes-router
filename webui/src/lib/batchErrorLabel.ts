/**
 * APEX_V1 D11:批量操作失败 toast 的 ID 前缀守卫。
 *
 * 后端 `BatchItem.id` 与前端 `BatchItemResult.id` 契约错位(或缺字段)时,
 * 裸模板 `` `#${item.id}: ` `` 会渲染出 `#undefined` 脏文案;
 * id falsy 时降级为纯错误文案。
 *
 * HORIZON_V1 D4(NM-24):文件名曾为 `idLabel.ts` 而导出只有 `batchErrorLabel`
 * (名实不符),现随导出正名;`#<n>` 中的 n 是**自增整数**(TERMS.md §2「内部编号」),
 * 与 `qualifiedName.ts` 的展示组合身份不同,不复用同一 sigil 语义。
 */
export function batchErrorLabel(id: number | string | null | undefined, error?: string | null): string {
  const hasId = id !== null && id !== undefined && id !== ''
  return hasId ? `#${id}: ${error ?? ''}` : `${error ?? ''}`
}
