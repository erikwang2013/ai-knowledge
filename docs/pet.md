# 项目宠物 · 明眸（Mingmou）

> 知识库的守夜猫头鹰：一双明眸盯住引用与原文，索引缺了哪块它先看见。
> 站点入口：[首页 · 项目宠物](https://package.erik.xyz/ai-knowledge/#pet)（英文：[/en/#pet](https://package.erik.xyz/ai-knowledge/en/#pet)）· 项目图集：`assets/pet/zh/` 与 `assets/pet/en/`（站点另存一套自用副本于 `site/assets/img/`）

<img src="../assets/pet/zh/mingmou-onduty.svg" width="220" alt="明眸（Mingmou）值守形态">

## 1. 这是谁

**明眸（Mingmou）** 是 ai-knowledge 的项目宠物，一只圆滚滚的守夜猫头鹰。

名字取「明眸善睐」——眼睛明亮、看得清楚，对应 RAG 最关键的两件事：**检索时从索引里找得准，回答时引用来源看得清**。它和 bee-rust / bee-rust-admin 的蜜蜂宠物没有任何共用形象：猫头鹰、青色羽毛、米白面部盘、蜜色大眼，全部为本项目原创绘制（SVG 矢量，无外部素材）。

形象里的每一处特征都对应平台里的一个职责：

| 特征 / 道具 | 含义 |
|---|---|
| 一双蜜色大眼（带星点高光） | 「明眸」本身：盯住引用与原文，看得清才答得准 |
| 米白面部盘 + 耳羽 | 猫头鹰的定位雷达：夜里也能从索引里找到那一段 |
| 胸前翻开的书本徽章 | 分块真源（MySQL）与索引一致，知识入库的质检章 |
| 翻开的书 + 书签（值守形态） | 知识库待命，随时可检索、可问答 |
| 放大镜 + `?`（查证形态） | 逐条核对 `[1][2]` 引用出处、回看原文 |
| 皇冠（超管形态） | 平台管理员跨租户巡检 |
| `zZ`（打盹形态） | 深夜没有问答，worker 也闲下来 |
| 炸起的羽毛 + `INJECT` 纸张（警觉形态） | 检出提示注入，当场拦下 |

## 2. 五种状态

五种状态对应平台里的不同场景，SVG 文件名固定，中文与英文各一套（英文版 `<title>` / `<desc>` 为英文）。

| 预览 | 状态 | 颜文字 | 站内文案（中 / 英） | 出现位置 |
|---|---|---|---|---|
| <img src="../assets/pet/zh/mingmou-onduty.svg" width="72" alt="值守"> | **值守** `mingmou-onduty.svg` | `(⌐■_■)` | 知识库待命，分块真源与索引一致 / Knowledge base ready; chunks and index agree | 首页首屏主宠物 · 首页状态卡 · 返回顶部按钮（仅图片，无文字）· 品牌头像 / favicon / OG 图 |
| <img src="../assets/pet/zh/mingmou-verifying.svg" width="72" alt="查证"> | **查证** `mingmou-verifying.svg` | `(・_・)?` | 逐条核对引用出处，回看原文 / Checking each citation against the source | 首页状态卡 · 404 页面（举着放大镜翻索引） |
| <img src="../assets/pet/zh/mingmou-superuser.svg" width="72" alt="超管"> | **超管** `mingmou-superuser.svg` | `(＾▽＾)` | 平台管理员入场，跨租户巡检 / Platform admin on a cross-tenant tour | 首页状态卡 |
| <img src="../assets/pet/zh/mingmou-dozing.svg" width="72" alt="打盹"> | **打盹** `mingmou-dozing.svg` | `(-_-)zZ` | 深夜问答归零，worker 也闲了 / No questions at night; workers idle too | 首页状态卡 |
| <img src="../assets/pet/zh/mingmou-alarmed.svg" width="72" alt="警觉"> | **警觉** `mingmou-alarmed.svg` | `(⊙_⊙)!` | 检出提示注入，当场拦下 / Prompt injection spotted, blocked at once | 首页状态卡（羽毛炸起、举起双翅，爪边是 `INJECT` 纸张） |

另有一枚头像 `mingmou-head.svg`（viewBox `0 0 256 256`），用于导航栏品牌位与页脚；`assets/favicon.svg` 是圆形镜片底 + 明眸头像的独立图标（站点副本在 `site/assets/favicon.svg`）。

## 3. 十二种表情

首页「项目宠物」区块的十二个表情按钮：**点缩略图打开弹框放大**，**点缩略图下方的名字切换主舞台形态**；首屏大宠物上的「换一种表情 ↻」按同一顺序循环。每个表情 SVG 自带该表情的情绪特效与循环动画，并遵循 `prefers-reduced-motion`。

| 预览 | 中文 | English | `data-mood` | 表情与情绪特效 |
|---|---|---|---|---|
| <img src="../assets/pet/zh/expressions/smile.svg" width="64" alt="笑"> | 笑 | Smile | `smile` | 弯眼笑 + 星光 spark |
| <img src="../assets/pet/zh/expressions/joy.svg" width="64" alt="欢乐"> | 欢乐 | Joy | `joy` | 张口笑 + 彩带 confetti |
| <img src="../assets/pet/zh/expressions/cry.svg" width="64" alt="哭"> | 哭 | Cry | `cry` | 泪痕 + 眼泪 tear |
| <img src="../assets/pet/zh/expressions/depressed.svg" width="64" alt="沮丧"> | 沮丧 | Depressed | `depressed` | 垂眼 + 小雨云 rain + 云朵漂移 |
| <img src="../assets/pet/zh/expressions/terrified.svg" width="64" alt="惊恐"> | 惊恐 | Terrified | `terrified` | 瞪大眼 + 震惊线 shock + 汗滴 + 举翅 |
| <img src="../assets/pet/zh/expressions/angry.svg" width="64" alt="愤怒"> | 愤怒 | Angry | `angry` | 压眉 + 冒气 steam + 青筋 + 张翅 |
| <img src="../assets/pet/zh/expressions/coquettish.svg" width="64" alt="撒娇"> | 撒娇 | Coquettish | `coquettish` | 眨眼 + 爱心 heart + 星光 |
| <img src="../assets/pet/zh/expressions/cute.svg" width="64" alt="卖萌"> | 卖萌 | Cute | `cute` | 星点高光眼 + 双翅贴脸 + 星光 spark |
| <img src="../assets/pet/zh/expressions/pleasing.svg" width="64" alt="讨好"> | 讨好 | Pleasing | `pleasing` | 恳求眉 + 汗滴 sweat + 星光 |
| <img src="../assets/pet/zh/expressions/knocking.svg" width="64" alt="敲打"> | 敲打 | Knocking | `knocking` | 抬翅敲击 knock + 敲击线 + 冒气 |
| <img src="../assets/pet/zh/expressions/facepalm.svg" width="64" alt="捂脸"> | 捂脸 | Facepalm | `facepalm` | 翅膀捂眼 palm + 汗滴 + 冒气 |
| <img src="../assets/pet/zh/expressions/tongue.svg" width="64" alt="吐舌头"> | 吐舌头 | Tongue Out | `tongue` | 吐舌 + 眨眼 + 星光 |

按钮里还展示一份互动代码 `:emoji-<data-mood>:`（如 `:emoji-smile:`），仅作装饰展示。

## 4. 资产与文件

中英文图集完全独立、文件名与尺寸一致。项目自用图集在 `assets/pet/`（文档与后续产品界面引用这一份），静态站点另存一套自用副本在 `site/assets/img/`，两者互不引用：

```
assets/                                 # 项目宠物图集（文档 / 产品使用）
├── favicon.svg                         # 圆形镜片底 + 明眸头像（256）
└── pet/
    ├── zh/
    │   ├── mingmou-head.svg            # 256×256 头像
    │   ├── mingmou-onduty.svg          # 512×512 值守（翻开的书 + 书签）
    │   ├── mingmou-verifying.svg       # 512×512 查证（放大镜 + ?）
    │   ├── mingmou-superuser.svg       # 512×512 超管（皇冠）
    │   ├── mingmou-dozing.svg          # 512×512 打盹（zZ）
    │   ├── mingmou-alarmed.svg         # 512×512 警觉（举翅 + INJECT 纸张）
    │   └── expressions/*.svg           # 512×512 × 12 表情
    └── en/                             # 同结构，英文 <title> / <desc>

site/assets/                            # 站点自用副本（构建站点时使用）
├── favicon.svg
└── img/
    ├── zh/og.svg / og.png              # 1280×640 社交分享图（明眸值守 + 中文标题）
    ├── zh/pet/ ...                     # 同 assets/pet/zh
    └── en/ ...                         # 同结构，英文 OG
```

- **视觉语言**：青蓝羽毛 `#2E8FA8 / #5CC0D6 / #1F6F86`、米白面部盘与腹部 `#FFF6E2 / #FFF3D6`、蜜色虹膜与喙 `#FFC12B / #F0A81E`、深棕描边 `#3A2A1A`、腮红 `#E88B6A`；圆润粗短翅膀、大眼双高光、书页与放大镜。青蓝主色与站点青色变量一致，蜜色点缀与 `--honey` 呼应。
- **站内交互**（`site/assets/js/site.js`）：
  - `faces` 数组保存中英文表情名，驱动首屏「换一种表情 ↻」与主舞台切换；增删表情时两边保持同一顺序。
  - 可放大元素选择器包含 `.pet-state img`、`.mood-stage img`、`.pet-stage__pet img`、`.expression img`、`.nf-pet`，点图打开 `<dialog class="lightbox">` 弹框，点关闭按钮 / 遮罩 / Esc 关闭。
  - 返回顶部按钮 `.to-top` 里**只有 `mingmou-onduty.svg` 一张图片，没有任何文字**（仅 `aria-label` 供读屏）。
  - `prefers-reduced-motion` 下 CSS 动画停用，three.js 背景不加载，情绪特效静止显示。
- **替换 / 新增**：保持同名同 `viewBox`（状态与表情 512×512、头像 256×256）即可直接替换；新增表情需同步：SVG 文件（`assets/pet/` 与站点副本 `site/assets/img/`，zh / en）、首页 `.expression-grid` 的按钮、`site.js` 的 `faces` 数组、`search-index.json` 里宠物条目的描述。修改 OG 后重新生成 PNG：
  ```bash
  rsvg-convert site/assets/img/zh/og.svg -w 1280 -o site/assets/img/zh/og.png
  rsvg-convert site/assets/img/en/og.svg -w 1280 -o site/assets/img/en/og.png
  ```

## 5. 许可说明

明眸（Mingmou）是 ai-knowledge 的**原创项目宠物设计**，不再复用 bee-rust / bee-rust-admin 的宠物或图片资产；随本项目以 Apache-2.0 许可分发。
