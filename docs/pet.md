# 项目宠物 · 阿知（Zhi）

> 知识蜂巢的值守蜂：管钥匙、核引用、守知识库。
> 站点入口：[首页 · 项目宠物](https://ai-knowledge.erik.xyz/#pet)（英文：[/en/#pet](https://ai-knowledge.erik.xyz/en/#pet)）· 图集：`site/assets/img/zh/pet/` 与 `site/assets/img/en/pet/`

<img src="../site/assets/img/zh/pet/zhi-onduty.svg" width="220" alt="阿知（Zhi）值守形态">

## 1. 这是谁

**阿知（Zhi）** 是 ai-knowledge 的项目宠物，形象是一只圆滚滚的蜂巢值守蜂。名字取「知」——知识、知道；英文名 Zhi 与中文同音。

形象里的每一件道具都对应平台里的一个职责：

| 道具 / 特征 | 含义 |
|---|---|
| 胸前六边形对勾胸章 | 知识入库的质检章：解析、分块、索引都核验过 |
| 手里提的钥匙 | 管知识库的钥匙（组织隔离：钥匙只开自己的库） |
| 放大镜（查证形态） | 逐条核对 `[1][2]` 引用出处、回看原文 |
| 皇冠（超管形态） | 平台管理员跨租户巡检 |
| `zZ`（打盹形态） | 深夜没有问答，worker 也闲下来 |
| 写着 `INJECT` 的纸张（竖针形态） | 检出提示注入，当场拦下 |
| 蜂巢 / 六边形 | 全站视觉语言：蜂巢背景、站点卡片、OG 图、favicon |

## 2. 五种状态

五种状态对应平台里的不同场景，SVG 文件名固定，中文与英文各一套（英文版 `<title>` / `<desc>` 为英文）。

| 预览 | 状态 | 颜文字 | 站内文案（中 / 英） | 出现位置 |
|---|---|---|---|---|
| <img src="../site/assets/img/zh/pet/zhi-onduty.svg" width="72" alt="值守"> | **值守** `zhi-onduty.svg` | `(⌐■_■)` | 知识库待命，分块真源与索引一致 / Knowledge base ready; chunks and index agree | 首页首屏主宠物 · 首页状态卡 · 返回顶部按钮（仅图片，无文字）· 品牌头像 / favicon / OG 图 |
| <img src="../site/assets/img/zh/pet/zhi-verifying.svg" width="72" alt="查证"> | **查证** `zhi-verifying.svg` | `(・_・)?` | 逐条核对引用出处，回看原文 / Checking each citation against the source | 首页状态卡 · 404 页面（拿着放大镜翻索引） |
| <img src="../site/assets/img/zh/pet/zhi-superuser.svg" width="72" alt="超管"> | **超管** `zhi-superuser.svg` | `(＾▽＾)` | 平台管理员入场，跨租户巡检 / Platform admin on a cross-tenant tour | 首页状态卡 |
| <img src="../site/assets/img/zh/pet/zhi-dozing.svg" width="72" alt="打盹"> | **打盹** `zhi-dozing.svg` | `(-_-)zZ` | 深夜问答归零，worker 也闲了 / No questions at night; workers idle too | 首页状态卡 |
| <img src="../site/assets/img/zh/pet/zhi-alarmed.svg" width="72" alt="竖针"> | **竖针** `zhi-alarmed.svg` | `(#°益°)` | 检出提示注入，当场拦下 / Prompt injection spotted, blocked at once | 首页状态卡（竖着尾针，手持 INJECT 纸张） |

另有一枚头像 `zhi-head.svg`（viewBox `0 0 256 256`），用于导航栏品牌位、页脚与 favicon 同款造型；`site/assets/favicon.svg` 是加了六边形底的独立图标。

## 3. 十二种表情

首页「项目宠物」区块的十二个表情按钮：**点缩略图打开弹框放大**，**点缩略图下方的名字切换主舞台形态**；首屏大宠物上的「换一种表情 ↻」按同一顺序循环。每个表情 SVG 自带该表情的情绪特效与循环动画，并遵循 `prefers-reduced-motion`。

| 预览 | 中文 | English | `data-mood` | 情绪特效 |
|---|---|---|---|---|
| <img src="../site/assets/img/zh/pet/expressions/smile.svg" width="64" alt="笑"> | 笑 | Smile | `smile` | 星光 spark |
| <img src="../site/assets/img/zh/pet/expressions/joy.svg" width="64" alt="欢乐"> | 欢乐 | Joy | `joy` | 彩带 confetti + 弹跳 |
| <img src="../site/assets/img/zh/pet/expressions/cry.svg" width="64" alt="哭"> | 哭 | Cry | `cry` | 眼泪 tear |
| <img src="../site/assets/img/zh/pet/expressions/depressed.svg" width="64" alt="沮丧"> | 沮丧 | Depressed | `depressed` | 雨滴 rain + 漂移 |
| <img src="../site/assets/img/zh/pet/expressions/terrified.svg" width="64" alt="惊恐"> | 惊恐 | Terrified | `terrified` | 震惊 shock + 汗滴 + 抖动 |
| <img src="../site/assets/img/zh/pet/expressions/angry.svg" width="64" alt="愤怒"> | 愤怒 | Angry | `angry` | 冒气 steam + 抖动 |
| <img src="../site/assets/img/zh/pet/expressions/coquettish.svg" width="64" alt="撒娇"> | 撒娇 | Coquettish | `coquettish` | 爱心 heart + 弹跳 |
| <img src="../site/assets/img/zh/pet/expressions/cute.svg" width="64" alt="卖萌"> | 卖萌 | Cute | `cute` | 星光 spark + 弹跳 |
| <img src="../site/assets/img/zh/pet/expressions/pleasing.svg" width="64" alt="讨好"> | 讨好 | Pleasing | `pleasing` | 星光 spark + 汗滴 + 摇摆 |
| <img src="../site/assets/img/zh/pet/expressions/knocking.svg" width="64" alt="敲打"> | 敲打 | Knocking | `knocking` | 敲击 knock + 敲击线 + 冒气 |
| <img src="../site/assets/img/zh/pet/expressions/facepalm.svg" width="64" alt="捂脸"> | 捂脸 | Facepalm | `facepalm` | 手掌 palm + 汗滴 + 冒气 |
| <img src="../site/assets/img/zh/pet/expressions/tongue.svg" width="64" alt="吐舌头"> | 吐舌头 | Tongue Out | `tongue` | 星光 spark |

按钮里还展示一份互动代码 `:emoji-<data-mood>:`（如 `:emoji-smile:`），仅作装饰展示。

## 4. 资产与文件

中英文图集完全独立、文件名与尺寸一致，切换语言时站点引用的图片整套切换：

```
site/assets/
├── favicon.svg                         # 六边形底 + 阿知头像（256）
└── img/
    ├── zh/
    │   ├── og.svg / og.png             # 1280×640 社交分享图（阿知值守 + 中文标题）
    │   └── pet/
    │       ├── zhi-head.svg            # 256×256 头像
    │       ├── zhi-onduty.svg          # 512×512 值守
    │       ├── zhi-verifying.svg       # 512×512 查证（放大镜 + ?）
    │       ├── zhi-superuser.svg       # 512×512 超管（皇冠）
    │       ├── zhi-dozing.svg          # 512×512 打盹（zZ）
    │       ├── zhi-alarmed.svg         # 512×512 竖针（INJECT 纸张）
    │       └── expressions/*.svg       # 512×512 × 12 表情
    └── en/                             # 同结构，英文 <title> / <desc> 与英文 OG
        └── pet/ ...
```

- **视觉语言**：蜂蜜色 `#FFC12B / #F0A81E`、深棕描边 `#3A2A1A`、青色 `#2E8FA8`、浅蓝翅膀 `#E4F2FB`，与站点 CSS 变量一致；圆润粗短四肢、大眼高光、六边形蜂巢。
- **站内交互**（`site/assets/js/site.js`）：
  - `faces` 数组保存中英文表情名，驱动首屏「换一种表情 ↻」与主舞台切换；增删表情时两边保持同一顺序。
  - 可放大元素选择器包含 `.pet-state img`、`.mood-stage img`、`.pet-stage__pet img`、`.expression img`、`.nf-pet`，点图打开 `<dialog class="lightbox">` 弹框，点关闭按钮 / 遮罩 / Esc 关闭。
  - 返回顶部按钮 `.to-top` 里**只有 `zhi-onduty.svg` 一张图片，没有任何文字**（仅 `aria-label` 供读屏）。
  - `prefers-reduced-motion` 下 CSS 动画停用，three.js 背景不加载，情绪特效静止显示。
- **替换 / 新增**：保持同名同 `viewBox`（状态与表情 512×512、头像 256×256）即可直接替换；新增表情需同步：SVG 文件（zh / en）、首页 `.expression-grid` 的按钮、`site.js` 的 `faces` 数组、`search-index.json` 里宠物条目的描述。修改 OG 后重新生成 PNG：
  ```bash
  rsvg-convert site/assets/img/zh/og.svg -w 1280 -o site/assets/img/zh/og.png
  rsvg-convert site/assets/img/en/og.svg -w 1280 -o site/assets/img/en/og.png
  ```

## 5. 许可说明

阿知的形象沿用 [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin) 的项目宠物画风，并为 ai-knowledge 改名、改文案（竖针形态的警示纸张改为 `INJECT`）与新增英文版。该视觉资产不属于 Apache-2.0 开源许可范围（见 bee-rust-admin 的 `ASSETS-LICENSE.md`）；二次分发或商用前请替换为自有形象或取得授权。
