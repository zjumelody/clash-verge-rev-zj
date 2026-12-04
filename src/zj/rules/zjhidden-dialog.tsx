// ZJ 定制：查看/新增/移除所有隐藏引用（含自定义文本）；从编辑器打开时保存后生效，从连接页打开时立即生效。
import { AddRounded, DeleteOutlineRounded } from '@mui/icons-material'
import { Alert, Button, Dialog, DialogActions, DialogContent, DialogTitle, IconButton, List, ListItem, ListItemText, TextField } from '@mui/material'
import { useState } from 'react'

import type { ZjHiddenEntry } from './zjhidden'

export const ZjHiddenDialog = ({ open, entries, immediate, busy, onDelete, onAddCustom, onClose }: {
  open: boolean
  entries: ZjHiddenEntry[]
  immediate?: boolean
  busy?: boolean
  onDelete: (entry: ZjHiddenEntry) => void | Promise<void>
  onAddCustom?: (text: string) => void | boolean | Promise<void | boolean>
  onClose: () => void
}) => {
  const [customOpen, setCustomOpen] = useState(false)
  const [customText, setCustomText] = useState('')

  const handleConfirmCustom = async () => {
    const trimmed = customText.trim()
    if (!trimmed || !onAddCustom) return
    const result = await onAddCustom(trimmed)
    if (result !== false) {
      setCustomOpen(false)
      setCustomText('')
    }
  }

  return (
    <>
      <Dialog open={open} onClose={onClose} fullWidth maxWidth="sm">
        <DialogTitle sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 1 }}>
          <span>隐藏项</span>
          {onAddCustom && (
            <Button
              size="small"
              variant="outlined"
              color="inherit"
              startIcon={<AddRounded />}
              disabled={busy}
              onClick={() => setCustomOpen(true)}
              sx={{ whiteSpace: 'nowrap' }}
            >
              添加自定义隐藏
            </Button>
          )}
        </DialogTitle>
        <DialogContent>
          <Alert severity="info">
            {immediate
              ? '仅影响 ZJ连接显示，不停用规则。新增或删除后立即生效。分组隐藏优先，单条无法覆盖；value 同名时先按分组解释。'
              : '仅影响 ZJ连接显示，不停用规则。新增或删除后点编辑器的「保存」。分组隐藏优先，单条无法覆盖；value 同名时先按分组解释。'}
          </Alert>
          <List>
            {entries.map((h) => (
              <ListItem key={h.id} secondaryAction={<IconButton disabled={busy} onClick={() => void onDelete(h)} title="移除隐藏"><DeleteOutlineRounded /></IconButton>}>
                <ListItemText primary={h.custom !== undefined ? `自定义：${h.custom}` : h.host !== undefined ? `主机：${h.host}` : h.process !== undefined ? `进程：${h.process}` : h.group !== undefined ? `分组：${h.group}` : `${h.type ? `${h.type}：` : '值/分组：'}${h.value ?? '（未知条目，可删除或原文编辑）'}`} />
              </ListItem>
            ))}
          </List>
          {!entries.length && '暂无隐藏项'}
        </DialogContent>
        <DialogActions><Button onClick={onClose}>返回</Button></DialogActions>
      </Dialog>
      <Dialog open={customOpen} onClose={() => !busy && setCustomOpen(false)} fullWidth maxWidth="sm">
        <DialogTitle>添加自定义隐藏</DialogTitle>
        <DialogContent>
          <TextField
            autoFocus
            fullWidth
            label="包含的文本（忽略大小写，非正则）"
            value={customText}
            onChange={(e) => setCustomText(e.target.value)}
            sx={{ mt: 1 }}
            helperText="匹配主机、IP、端口、来源、进程/路径、规则/值、链路、状态和界面编号；不停止采集。"
          />
        </DialogContent>
        <DialogActions>
          <Button disabled={busy} onClick={() => setCustomOpen(false)}>取消</Button>
          <Button disabled={busy || !customText.trim()} onClick={() => void handleConfirmCustom()}>确定</Button>
        </DialogActions>
      </Dialog>
    </>
  )
}
