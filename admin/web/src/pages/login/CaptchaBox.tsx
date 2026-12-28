import { useRef, useState } from 'react';
import { Button, Space, Typography, theme } from 'antd';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import UndoOutlined from '@ant-design/icons/es/icons/UndoOutlined';
import type { CaptchaAnswer, CaptchaData } from '../../api/types';
import { useI18n } from '../../i18n';
import {
  clickAnswer,
  keyboardSliderAnswer,
  rotateAnswer,
  sliderAnswerWithTrail,
  toImagePoint,
  toTrail,
  type RawTrailSample,
} from './captcha';

interface Props {
  data: CaptchaData;
  /** 交互完成时回调（未完成传 null），登录页把它拼进登录体；
   *  父组件换验证码时用 `key={data.key}` 重挂本组件，内部状态随之清零。 */
  onAnswer: (a: CaptchaAnswer | null) => void;
  /** 换一张 */
  onRefresh: () => void;
}

/** 归一化到 (-180, 180]，避免拖几圈后角度无限增大。 */
function wrapDeg(deg: number): number {
  return (((deg + 180) % 360) + 360) % 360 - 180;
}

const srOnly: React.CSSProperties = {
  position: 'absolute', width: 1, height: 1, padding: 0, margin: -1,
  overflow: 'hidden', clip: 'rect(0, 0, 0, 0)', whiteSpace: 'nowrap', border: 0,
};

/**
 * 图形验证码交互区（poster-rust 的三种类型）。
 *
 * 坐标口径见 `./captcha.ts` 的模块注释：图片按**原始像素**交互，界面缩放
 * （窄屏 max-width 生效时）靠 `scale` 换算回去。指针与键盘两条路径共用同一份答案逻辑。
 */
export default function CaptchaBox({ data, onAnswer, onRefresh }: Props) {
  const { t } = useI18n();
  const { token } = theme.useToken();
  const imgRef = useRef<HTMLImageElement>(null);
  const [scale, setScale] = useState(1);
  /** 最新值放 ref：指针抬起要用的值不能等 React 的下一次渲染 */
  const xRef = useRef(0);
  const degRef = useRef(0);
  /** `trail`：本次拖拽的原始采样（坐标 + 时间戳），抬起时换算成插件要的轨迹。 */
  const drag = useRef<{ px: number; x: number; trail: RawTrailSample[] } | null>(null);
  const rot = useRef<{ start: number; deg: number } | null>(null);

  const [x, setX] = useState(0);
  const [deg, setDeg] = useState(0);
  const [points, setPoints] = useState<[number, number][]>([]);
  const [focusType, setFocusType] = useState<'slider' | 'rotate' | 'click' | null>(null);
  /** 点选验证码的键盘准星（图片像素坐标） */
  const [reticle, setReticle] = useState<[number, number] | null>(null);

  const targets = data.extra.texts ?? [];
  const maxX = (imgRef.current?.naturalWidth ?? 300) - (data.extra.puzzle_w ?? 50);

  /** 图片的显示尺寸 ÷ 原始尺寸：原尺寸显示时为 1，窄屏被 max-width 压过才小于 1。 */
  const onLoad = (el: HTMLImageElement) => setScale(el.clientWidth / el.naturalWidth || 1);

  const naturalSize = () => {
    const im = imgRef.current;
    return { width: im?.naturalWidth || 300, height: im?.naturalHeight || 200 };
  };
  const focusOutline = (active: boolean): React.CSSProperties =>
    active ? { outline: `2px solid ${token.colorPrimary}`, outlineOffset: -2 } : {};

  // ── 滑块：拖动拼图块 ────────────────────────────────
  // 拖拽过程顺手录轨迹（起点在按下、末点在抬起，`t` 用 performance.now()）：
  // 后端 `[auth] captcha_trajectory` 开着时插件要这份轨迹判「像不像人」。
  const onPieceDown = (e: React.PointerEvent<HTMLImageElement>) => {
    drag.current = { px: e.clientX, x: xRef.current, trail: [[e.clientX, e.clientY, performance.now()]] };
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const onPieceMove = (e: React.PointerEvent<HTMLImageElement>) => {
    const d = drag.current;
    if (!d) return;
    d.trail.push([e.clientX, e.clientY, performance.now()]);
    const next = Math.min(Math.max(d.x + (e.clientX - d.px) / scale, 0), Math.max(maxX, 0));
    xRef.current = next;
    setX(next);
  };
  const onPieceUp = (e: React.PointerEvent<HTMLImageElement>) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    // 轨迹照常上报（开关关着时插件直接放行），一条码路。换算口径见 captcha.ts 的 toTrail。
    // 注意轨迹记的是**指针在图上划过的位置**，不是被夹在 [0, maxX] 里的拼图块 x：
    // 后者是人手轨迹经过夹取后的样子，拿它算线性度会把「甩出去」抹平。
    const im = imgRef.current;
    const trail = im
      ? toTrail(
          [...d.trail, [e.clientX, e.clientY, performance.now()] as RawTrailSample],
          im.getBoundingClientRect(),
          { width: im.naturalWidth, height: im.naturalHeight },
        )
      : [];
    onAnswer(sliderAnswerWithTrail(xRef.current, trail));
  };
  const onPieceKeyDown = (e: React.KeyboardEvent<HTMLImageElement>) => {
    const keys = ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'];
    if (!keys.includes(e.key)) return;
    e.preventDefault();
    const limit = Math.max(maxX, 0);
    const prev = xRef.current;
    let next = prev;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') next -= 5;
    else if (e.key === 'ArrowRight' || e.key === 'ArrowUp') next += 5;
    else if (e.key === 'Home') next = 0;
    else next = limit;
    next = Math.min(Math.max(next, 0), limit);
    if (next === prev) return;
    xRef.current = next;
    setX(next);
    onAnswer(keyboardSliderAnswer(prev, next, 0));
  };

  // ── 旋转：拖动图片 ──────────────────────────────────
  /** 指针相对图片中心的角度（屏幕坐标 y 向下，顺时针增大 —— 与 CSS rotate 同向）。 */
  const angleAt = (e: React.PointerEvent<HTMLImageElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    return (Math.atan2(e.clientY - (r.top + r.height / 2), e.clientX - (r.left + r.width / 2)) * 180) / Math.PI;
  };
  const onRotDown = (e: React.PointerEvent<HTMLImageElement>) => {
    rot.current = { start: angleAt(e), deg: degRef.current };
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const onRotMove = (e: React.PointerEvent<HTMLImageElement>) => {
    const r = rot.current;
    if (!r) return;
    const next = wrapDeg(r.deg + (angleAt(e) - r.start));
    degRef.current = next;
    setDeg(next);
  };
  const onRotUp = () => {
    if (!rot.current) return;
    rot.current = null;
    onAnswer(rotateAnswer(degRef.current));
  };
  const onRotKeyDown = (e: React.KeyboardEvent<HTMLImageElement>) => {
    let next = degRef.current;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') next = wrapDeg(next + 5);
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') next = wrapDeg(next - 5);
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = 180;
    else return;
    e.preventDefault();
    degRef.current = next;
    setDeg(next);
    onAnswer(rotateAnswer(next));
  };

  // ── 点击：按提示顺序点图 ────────────────────────────
  const addPoint = (point: [number, number]) => {
    if (points.length >= targets.length) return; // 点够了就停，多出来的点击会白费一次尝试
    const next: [number, number][] = [...points, point];
    setPoints(next);
    onAnswer(clickAnswer(next, targets.length));
  };
  const undoPoint = () => {
    const next = points.slice(0, -1);
    setPoints(next);
    onAnswer(clickAnswer(next, targets.length));
  };
  const onImageDown = (e: React.PointerEvent<HTMLImageElement>) => {
    const im = e.currentTarget;
    addPoint(toImagePoint(e.clientX, e.clientY, im.getBoundingClientRect(), {
      width: im.naturalWidth,
      height: im.naturalHeight,
    }));
  };
  const onImageKeyDown = (e: React.KeyboardEvent<HTMLImageElement>) => {
    const size = naturalSize();
    const cur = reticle ?? [Math.round(size.width / 2), Math.round(size.height / 2)];
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      const step = 10;
      const nx = Math.min(Math.max(cur[0] + (e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0), 0), size.width);
      const ny = Math.min(Math.max(cur[1] + (e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0), 0), size.height);
      setReticle([Math.round(nx * 100) / 100, Math.round(ny * 100) / 100]);
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      if (points.length >= targets.length) return;
      setReticle(cur);
      addPoint([Math.round(cur[0] * 100) / 100, Math.round(cur[1] * 100) / 100]);
    } else if (e.key === 'Backspace' || e.key === 'Delete') {
      if (points.length === 0) return;
      e.preventDefault();
      undoPoint();
    }
  };

  const box: React.CSSProperties = {
    position: 'relative',
    display: 'inline-block',
    lineHeight: 0,
    border: `1px solid ${token.colorBorderSecondary}`,
    borderRadius: token.borderRadius,
    overflow: 'hidden',
    userSelect: 'none',
    touchAction: 'none', // 触屏拖动时别把页面一起滚了
  };
  // click / slider 的图是背景，指针事件挂它上面；rotate 的图要跟着转，单独一份样式
  const baseImg: React.CSSProperties = { display: 'block', maxWidth: '100%' };

  const hint =
    data.type === 'click'
      ? t('login.captcha_click_hint')
      : data.type === 'rotate'
        ? t('login.captcha_rotate_hint')
        : t('login.captcha_slider_hint');
  const kbHint = data.type === 'click'
    ? t('login.captcha_kb_click_hint')
    : t('login.captcha_kb_adjust_hint');

  return (
    <Space orientation="vertical" size={6} style={{ width: '100%' }}>
      <Typography.Text id="captcha-hint" type="secondary" style={{ fontSize: 12 }}>
        {hint}
      </Typography.Text>
      <span id="captcha-kb-hint" style={srOnly}>{kbHint}</span>

      {data.type === 'click' && (
        <Space size={4} wrap style={{ rowGap: 4 }}>
          {targets.map((tg) => (
            <span
              key={tg.order}
              style={{
                padding: '0 6px',
                border: `1px solid ${token.colorBorderSecondary}`,
                borderRadius: token.borderRadiusSM,
                fontSize: 13,
                lineHeight: '20px',
              }}
            >
              {tg.order}.{' '}
              {tg.thumb ? <img src={tg.thumb} alt="" height={16} style={{ verticalAlign: '-3px' }} /> : tg.text}
            </span>
          ))}
        </Space>
      )}

      <div style={box} role="group" aria-label={t('login.captcha_region_label')}>
        {data.type === 'rotate' ? (
          <img
            ref={imgRef}
            src={data.image}
            alt=""
            draggable={false}
            tabIndex={0}
            role="slider"
            aria-label={t('login.captcha_rotate_label')}
            aria-valuemin={-180}
            aria-valuemax={180}
            aria-valuenow={Math.round(deg)}
            aria-valuetext={`${Math.round(deg)}°`}
            aria-describedby="captcha-hint captcha-kb-hint"
            onLoad={(e) => onLoad(e.currentTarget)}
            onFocus={() => setFocusType('rotate')}
            onBlur={() => setFocusType(null)}
            onKeyDown={onRotKeyDown}
            onPointerDown={onRotDown}
            onPointerMove={onRotMove}
            onPointerUp={onRotUp}
            onPointerCancel={onRotUp}
            style={{ ...baseImg, transform: `rotate(${deg}deg)`, cursor: 'grab', ...focusOutline(focusType === 'rotate') }}
          />
        ) : (
          <img
            ref={imgRef}
            src={data.image}
            alt=""
            draggable={false}
            aria-hidden={data.type !== 'click' ? true : undefined}
            tabIndex={data.type === 'click' ? 0 : undefined}
            role={data.type === 'click' ? 'button' : undefined}
            aria-label={data.type === 'click' ? t('login.captcha_click_label') : undefined}
            aria-describedby={data.type === 'click' ? 'captcha-hint captcha-kb-hint' : undefined}
            onLoad={(e) => onLoad(e.currentTarget)}
            onFocus={data.type === 'click' ? () => {
              setFocusType('click');
              const size = naturalSize();
              setReticle((r) => r ?? [Math.round(size.width / 2), Math.round(size.height / 2)]);
            } : undefined}
            onBlur={data.type === 'click' ? () => setFocusType(null) : undefined}
            onKeyDown={data.type === 'click' ? onImageKeyDown : undefined}
            onPointerDown={data.type === 'click' ? onImageDown : undefined}
            style={{
              ...baseImg,
              cursor: data.type === 'click' ? 'crosshair' : 'default',
              ...(data.type === 'click' ? focusOutline(focusType === 'click') : {}),
            }}
          />
        )}

        {data.type === 'slider' && data.extra.puzzle && (
          <img
            src={data.extra.puzzle}
            alt=""
            draggable={false}
            tabIndex={0}
            role="slider"
            aria-label={t('login.captcha_slider_label')}
            aria-valuemin={0}
            aria-valuemax={Math.round(Math.max(maxX, 0))}
            aria-valuenow={Math.round(x)}
            aria-orientation="horizontal"
            aria-describedby="captcha-hint captcha-kb-hint"
            onFocus={() => setFocusType('slider')}
            onBlur={() => setFocusType(null)}
            onKeyDown={onPieceKeyDown}
            onPointerDown={onPieceDown}
            onPointerMove={onPieceMove}
            onPointerUp={onPieceUp}
            onPointerCancel={onPieceUp}
            style={{
              position: 'absolute',
              left: x * scale,
              top: '50%',
              transform: 'translateY(-50%)',
              cursor: 'ew-resize',
              ...focusOutline(focusType === 'slider'),
            }}
          />
        )}

        {data.type === 'click' &&
          points.map(([px, py], i) => (
            <span
              key={`${px}-${py}-${i}`}
              aria-hidden="true"
              style={{
                position: 'absolute',
                left: px * scale - 9,
                top: py * scale - 9,
                width: 18,
                height: 18,
                borderRadius: '50%',
                background: token.colorPrimary,
                color: token.colorTextLightSolid,
                fontSize: 12,
                lineHeight: '18px',
                textAlign: 'center',
              }}
            >
              {i + 1}
            </span>
          ))}

        {data.type === 'click' && reticle && focusType === 'click' && (
          <span
            aria-hidden="true"
            style={{
              position: 'absolute',
              left: reticle[0] * scale - 10,
              top: reticle[1] * scale - 10,
              width: 20,
              height: 20,
              borderRadius: '50%',
              border: `2px solid ${token.colorPrimary}`,
              boxSizing: 'border-box',
              pointerEvents: 'none',
            }}
          >
            <span style={{
              position: 'absolute', left: '50%', top: 0, bottom: 0, width: 1,
              background: token.colorPrimary, transform: 'translateX(-50%)',
            }} />
            <span style={{
              position: 'absolute', top: '50%', left: 0, right: 0, height: 1,
              background: token.colorPrimary, transform: 'translateY(-50%)',
            }} />
          </span>
        )}

        {data.type === 'click' && (
          <span style={srOnly} aria-live="polite">
            {t('login.captcha_click_value', { n: points.length, total: targets.length })}
            {reticle ? ` ${t('login.captcha_reticle_pos', { x: Math.round(reticle[0]), y: Math.round(reticle[1]) })}` : ''}
          </span>
        )}
      </div>

      <Space size={8}>
        <Button size="small" icon={<ReloadOutlined />} onClick={onRefresh}>
          {t('login.captcha_refresh')}
        </Button>
        {data.type === 'click' && points.length > 0 && (
          <Button size="small" icon={<UndoOutlined />} onClick={undoPoint}>
            {t('login.captcha_undo')}
          </Button>
        )}
      </Space>
    </Space>
  );
}
