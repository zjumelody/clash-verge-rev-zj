// ZJ 定制：仿 Surge 分组的“策略”下拉框及快捷 MATCH 策略切换按钮
import { ArrowDropDownRounded } from '@mui/icons-material'
import { Button, Divider, ListSubheader, Menu, MenuItem, TextField, Tooltip } from '@mui/material'
import { type ReactNode, useState } from 'react'

import {
  ADVANCED_POLICIES,
  BUILTIN_POLICIES,
  type PolicyOptions,
} from './zj-rule-utils'

interface Props {
  value: string
  onChange: (value: string) => void
  options: PolicyOptions
  label?: string
}

const buildPolicyMenuItems = (
  value: string,
  options: PolicyOptions,
  renderItem: (key: string, name: string, missing?: boolean) => ReactNode,
) => {
  const listed = new Set<string>([
    ...BUILTIN_POLICIES,
    ...ADVANCED_POLICIES,
    ...options.proxies,
    ...options.groups,
  ])
  const items: ReactNode[] = BUILTIN_POLICIES.map((name) =>
    renderItem(`b-${name}`, name),
  )
  if (options.proxies.length > 0) {
    items.push(<ListSubheader key="h-proxies">代理</ListSubheader>)
    options.proxies.forEach((name) => items.push(renderItem(`p-${name}`, name)))
  }
  if (options.groups.length > 0) {
    items.push(<ListSubheader key="h-groups">策略组</ListSubheader>)
    options.groups.forEach((name) => items.push(renderItem(`g-${name}`, name)))
  }
  items.push(<ListSubheader key="h-adv">高级</ListSubheader>)
  ADVANCED_POLICIES.forEach((name) => items.push(renderItem(`a-${name}`, name)))
  // 文件里写的策略在当前配置里不存在时，也要能显示出来
  if (value && !listed.has(value)) {
    items.push(<ListSubheader key="h-missing">当前配置里没有</ListSubheader>)
    items.push(renderItem(`m-${value}`, value, true))
  }
  return { items, missing: !!value && !listed.has(value) }
}

export const ZjPolicySelect = ({
  value,
  onChange,
  options,
  label = '策略',
}: Props) => {
  const { items } = buildPolicyMenuItems(value, options, (key, name, missing) => (
    <MenuItem
      key={key}
      value={name}
      sx={missing ? { color: 'warning.main' } : undefined}
    >
      {name}
    </MenuItem>
  ))

  return (
    <TextField
      select
      size="small"
      fullWidth
      label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      slotProps={{
        select: {
          MenuProps: { slotProps: { paper: { sx: { maxHeight: 420 } } } },
        },
      }}
    >
      {items}
    </TextField>
  )
}

export const ZJ_MATCH_KEEP_LABEL = '不修改，保持当前配置'

/** ZJ连接顶部「MATCH规则」快捷切换按钮：复用策略分组列表，首行为不修改。 */
export const ZjMatchPolicyButton = ({
  value,
  originalPolicy,
  options,
  disabled,
  onSelect,
}: {
  value: string
  originalPolicy?: string
  options: PolicyOptions
  disabled?: boolean
  onSelect: (policy: string) => void
}) => {
  const [anchorEl, setAnchorEl] = useState<HTMLElement | null>(null)
  const pick = (next: string) => {
    setAnchorEl(null)
    if (next !== value) onSelect(next)
  }
  const { items, missing } = buildPolicyMenuItems(value, options, (key, name, isMissing) => (
    <MenuItem
      key={key}
      selected={value === name}
      onClick={() => pick(name)}
      sx={isMissing ? { color: 'warning.main' } : undefined}
    >
      {name}
    </MenuItem>
  ))

  const keepLabel = originalPolicy
    ? `${ZJ_MATCH_KEEP_LABEL}：${originalPolicy}`
    : ZJ_MATCH_KEEP_LABEL
  const displayPolicy = value || originalPolicy
  const buttonText = displayPolicy ? `MATCH规则：${displayPolicy}` : 'MATCH规则'

  const tooltip = missing
    ? `当前配置里没有策略「${value}」，实际保持原配置 MATCH 规则${originalPolicy ? `（${originalPolicy}）` : ''}；点击重新选择`
    : value
      ? `当前已覆盖 MATCH 策略为：${value}（点击可切换或恢复默认）`
      : originalPolicy
        ? `当前使用配置默认 MATCH 规则：${originalPolicy}（点击可快捷覆盖）`
        : '点击快捷覆盖当前配置的 MATCH 策略（默认不修改）'

  return (
    <>
      <Tooltip title={tooltip}>
        <span>
          <Button
            size="small"
            variant={value ? 'contained' : 'outlined'}
            color={missing ? 'warning' : 'primary'}
            aria-haspopup="menu"
            aria-expanded={Boolean(anchorEl)}
            disabled={disabled}
            endIcon={<ArrowDropDownRounded />}
            onClick={(e) => setAnchorEl(e.currentTarget)}
            sx={{ whiteSpace: 'nowrap', maxWidth: 220 }}
          >
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>
              {buttonText}
            </span>
          </Button>
        </span>
      </Tooltip>
      <Menu
        anchorEl={anchorEl}
        open={Boolean(anchorEl)}
        onClose={() => setAnchorEl(null)}
        slotProps={{ paper: { sx: { maxHeight: 420 } } }}
      >
        <MenuItem selected={value === ''} onClick={() => pick('')}>
          {keepLabel}
        </MenuItem>
        <Divider />
        {items}
      </Menu>
    </>
  )
}
