/**
 * Keyboard shortcut reference shown by the help overlay.
 *
 * Hand-maintained: the source of truth is the global keydown handler in
 * `src/App.tsx`, the composer handler in `src/components/SessionPane.tsx`, and
 * `src/utils/emacsReadline.ts`. Keep this list in sync when bindings change.
 */

export interface ShortcutItem {
  keys: string[];
  label: string;
  note?: string;
}

export interface ShortcutGroup {
  group: string;
  items: ShortcutItem[];
}

export const SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    group: "全局",
    items: [
      { keys: ["⌘K"], label: "命令面板", note: "macOS" },
      { keys: ["Ctrl", "Shift", "K"], label: "命令面板", note: "任意位置" },
      { keys: ["Ctrl", "K"], label: "命令面板", note: "仅在输入框外" },
      { keys: ["?"], label: "打开 / 关闭本快捷键面板" },
      { keys: ["Esc"], label: "关闭最上层弹层或抽屉" },
    ],
  },
  {
    group: "工作台 (Alt)",
    items: [
      { keys: ["⌥N"], label: "新建会话" },
      { keys: ["⌥H"], label: "历史会话" },
      { keys: ["⌥G"], label: "Agents 配置" },
      { keys: ["⌥Q"], label: "额度总览" },
      { keys: ["⌥S"], label: "切换分屏" },
      { keys: ["⌥D"], label: "每轮文件变更面板" },
      { keys: ["⌥I"], label: "Git 状态与提交历史面板" },
      { keys: ["⌥A"], label: "审批中心" },
      { keys: ["⌥L"], label: "日志抽屉" },
      { keys: ["⌥B"], label: "会话侧栏" },
      { keys: ["⌥T"], label: "切换主题" },
      {
        keys: ["⌥⇧"],
        label: "在输入框内使用上述快捷键需加 Shift",
        note: "例如 ⌥⇧N",
      },
    ],
  },
  {
    group: "会话输入框",
    items: [
      { keys: ["Enter"], label: "发送" },
      { keys: ["Shift", "Enter"], label: "换行" },
      { keys: ["Ctrl", "J"], label: "换行" },
      { keys: ["/"], label: "唤起斜杠命令菜单" },
      { keys: ["↑", "↓"], label: "在命令菜单中移动" },
      { keys: ["Tab"], label: "补全选中项" },
    ],
  },
  {
    group: "输入框编辑 · 光标移动",
    items: [
      { keys: ["Ctrl", "A"], label: "跳到行首" },
      { keys: ["Ctrl", "E"], label: "跳到行尾" },
      { keys: ["Ctrl", "F"], label: "后移一个字符" },
      { keys: ["Ctrl", "B"], label: "前移一个字符" },
      { keys: ["Ctrl", "P"], label: "上一行" },
      { keys: ["Ctrl", "N"], label: "下一行" },
      { keys: ["⌥F"], label: "后移一个词" },
      { keys: ["⌥B"], label: "前移一个词" },
      { keys: ["⌥<"], label: "跳到开头" },
      { keys: ["⌥>"], label: "跳到结尾" },
    ],
  },
  {
    group: "输入框编辑 · 删除与撤销",
    items: [
      { keys: ["Ctrl", "D"], label: "删除后一个字符" },
      { keys: ["Ctrl", "H"], label: "删除前一个字符" },
      { keys: ["Ctrl", "K"], label: "删除到行尾" },
      { keys: ["Ctrl", "U"], label: "删除到行首" },
      { keys: ["Ctrl", "W"], label: "删除前一个词" },
      { keys: ["Ctrl", "Alt", "H"], label: "删除前一个词" },
      { keys: ["⌥D"], label: "删除后一个词" },
      { keys: ["⌥⌫"], label: "删除前一个词" },
      { keys: ["Ctrl", "Y"], label: "粘贴刚删除的内容" },
      { keys: ["⌥Y"], label: "轮换粘贴历史" },
      { keys: ["Ctrl", "_"], label: "撤销", note: "或 Ctrl+/" },
      { keys: ["Ctrl", "T"], label: "交换相邻字符" },
      { keys: ["⌥T"], label: "交换相邻词" },
      { keys: ["Ctrl", "O"], label: "在光标处插入换行" },
      { keys: ["⌥U"], label: "当前词转大写" },
      { keys: ["⌥L"], label: "当前词转小写" },
      { keys: ["⌥C"], label: "当前词首字母大写" },
      { keys: ["⌥\\"], label: "清除光标两侧空白" },
      { keys: ["Ctrl", "G"], label: "取消选区" },
    ],
  },
];
