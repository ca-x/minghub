import { LayerDialog } from '@cloudflare/kumo/components/layer-dialog'
import { Table } from '@cloudflare/kumo/components/table'
import { Loader } from '@cloudflare/kumo/components/loader'
import type { ReactNode } from 'react'
import { t } from './locale'

type ModalAction = {
  label: ReactNode
  onClick?: () => void
  variant?: 'primary' | 'destructive'
  loading?: boolean
  disabled?: boolean
  type?: 'button' | 'submit'
  form?: string
  name?: string
  value?: string
}

export function Modal({
  open,
  onOpenChange,
  title,
  description,
  size = 'base',
  dismissDisabled,
  children,
  action,
  dismissLabel,
  footer,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: ReactNode
  description?: ReactNode
  size?: 'sm' | 'base' | 'lg' | 'xl'
  dismissDisabled?: boolean
  children: ReactNode
  action?: ModalAction
  dismissLabel?: string
  footer?: ReactNode
}) {
  return (
    <LayerDialog.Root
      open={open}
      dismissDisabled={dismissDisabled}
      onOpenChange={(next: boolean) => {
        if (!dismissDisabled) onOpenChange(next)
      }}
    >
      <LayerDialog.Content size={size} closeLabel={t('关闭')}>
        <LayerDialog.Title>{title}</LayerDialog.Title>
        {description ? <LayerDialog.Description>{description}</LayerDialog.Description> : null}
        <LayerDialog.Body>
          {children}
          {footer ? <div className="modal-footer">{footer}</div> : null}
        </LayerDialog.Body>
        {action ? (
          <LayerDialog.Actions dismissLabel={dismissLabel ?? t('取消')}>
            <LayerDialog.Action
              variant={action.variant}
              loading={action.loading}
              disabled={action.disabled}
              onClick={action.onClick}
              type={action.type}
              form={action.form}
              name={action.name}
              value={action.value}
            >
              {action.label}
            </LayerDialog.Action>
          </LayerDialog.Actions>
        ) : null}
      </LayerDialog.Content>
    </LayerDialog.Root>
  )
}

export type Column<T> = {
  header: ReactNode
  cell: (row: T) => ReactNode
  align?: 'left' | 'center' | 'right'
  className?: string
}

export function DataTable<T>({
  rows,
  rowKey,
  columns,
  empty,
}: {
  rows: T[]
  rowKey: (row: T, index: number) => string
  columns: Column<T>[]
  empty?: ReactNode
}) {
  if (!rows.length && empty) return <>{empty}</>
  const align = (value?: 'left' | 'center' | 'right') =>
    value === 'right' ? 'text-right' : value === 'center' ? 'text-center' : undefined
  return (
    <div className="table-scroll">
      <Table>
        <Table.Header>
          <Table.Row>
            {columns.map((column, index) => (
              <Table.Head key={index} className={align(column.align)}>
                {column.header}
              </Table.Head>
            ))}
          </Table.Row>
        </Table.Header>
        <Table.Body>
          {rows.map((row, rowIndex) => (
            <Table.Row key={rowKey(row, rowIndex)}>
              {columns.map((column, index) => (
                <Table.Cell key={index} className={[align(column.align), column.className].filter(Boolean).join(' ') || undefined}>
                  {column.cell(row)}
                </Table.Cell>
              ))}
            </Table.Row>
          ))}
        </Table.Body>
      </Table>
    </div>
  )
}

export function PageLoading() {
  return (
    <div className="page-loading" role="status" aria-live="polite">
      <Loader size="base" aria-label={t('加载中')} />
    </div>
  )
}
