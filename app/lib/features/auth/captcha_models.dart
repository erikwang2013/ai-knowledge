import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' show Offset, Size;

/// 与 admin/web/src/pages/login/captcha.ts 对齐的纯逻辑（不碰 widget）：
/// 把交互操作换算成 poster-rust `Answer` 的 serde 表示，坐标一律为图片原始像素。

class CaptchaInput {
  const CaptchaInput({
    required this.enabled,
    required this.captchaId,
    required this.captcha,
  });

  const CaptchaInput.disabled()
      : enabled = false,
        captchaId = '',
        captcha = '';

  final bool enabled;
  final String captchaId;
  final Object? captcha;

  bool get hasAnswer =>
      captcha is String ? captcha.toString().isNotEmpty : captcha != null;
}

class SliderDrag {
  SliderDrag({
    required this.startGlobal,
    required this.startX,
    required this.stopwatch,
    required this.trail,
  });

  final Offset startGlobal;
  final double startX;
  final Stopwatch stopwatch;
  final List<TrailSample> trail;
}

class RotateDrag {
  const RotateDrag({required this.startAngle, required this.startDeg});

  final double startAngle;
  final double startDeg;
}

class TrailSample {
  const TrailSample(this.x, this.y, this.tMs);

  /// 显示区内的坐标（拖动事件）与相对起点的毫秒时间。
  final double x;
  final double y;
  final double tMs;
}

class ClickTarget {
  const ClickTarget({required this.text, required this.order, this.thumbBytes});

  final String text;
  final int order;
  final Uint8List? thumbBytes;
}

const int maxCaptchaTrailPoints = 200;

double round2(num n) => (n * 100).round() / 100;

/// 归一化到 (-180, 180]，避免拖几圈后角度无限增大。
double wrapDeg(double deg) => (((deg + 180) % 360) + 360) % 360 - 180;

/// 旋转答案：用户把图顺时针转了 [cssDeg] 回正 ⇒ 原图是被转了 -cssDeg 度。
Object rotateAnswer(double cssDeg) {
  final deg = ((-cssDeg % 360) + 360) % 360;
  return {'Rotate': round2(deg)};
}

/// 显示区内的点 → 图片像素坐标（图片按容器缩放时先换算）。
List<double> toImagePoint(
  double x,
  double y,
  Size displaySize,
  Size naturalSize,
) {
  final kx = displaySize.width > 0 ? naturalSize.width / displaySize.width : 1.0;
  final ky = displaySize.height > 0 ? naturalSize.height / displaySize.height : 1.0;
  return [round2(x * kx), round2(y * ky)];
}

/// 原始拖拽采样 → 图片像素 + 相对起点的毫秒（`[x, y, t]` 轨迹形状）。
/// 点数超过上限时抽稀，但保留末点（轨迹弦取首末两点）。
List<List<double>> toTrail(
  List<TrailSample> raw, {
  required Size displaySize,
  required Size naturalSize,
}) {
  if (raw.isEmpty) return const [];
  final t0 = raw.first.tMs;
  final step = (raw.length / maxCaptchaTrailPoints).ceil();
  final kept = <TrailSample>[];
  for (var i = 0; i < raw.length; i += step) {
    kept.add(raw[i]);
  }
  if ((raw.length - 1) % step != 0) kept.add(raw.last);
  return [
    for (final sample in kept)
      [
        ...toImagePoint(sample.x, sample.y, displaySize, naturalSize),
        round2(sample.tMs - t0),
      ],
  ];
}

/// 滑块答案（带轨迹）：`{"SliderWithTrail":{"x":…,"trail":[[x,y,t],…],"duration_ms":int}}`。
/// duration_ms 在插件里是 u64，必须取整。
Object sliderAnswerWithTrail(double x, List<List<double>> trail) {
  final lastT = trail.isNotEmpty ? trail.last[2] : 0.0;
  return {
    'SliderWithTrail': {
      'x': round2(x),
      'trail': trail,
      'duration_ms': lastT.round(),
    },
  };
}

/// 键盘调整滑块：合成一条 5 点、≥600ms、略非线性的轨迹，让可选的轨迹校验
/// 开启时键盘用户也能通过；x 仍是真实落点。
Object keyboardSliderAnswer(double fromX, double toX, int elapsedMs) {
  final duration = elapsedMs < 600 ? 600 : elapsedMs;
  final delta = toX - fromX;
  final trail = <List<double>>[
    [round2(fromX), 0, 0],
    [round2(fromX), 0, (duration * 0.15).roundToDouble()],
    [round2(fromX + delta * 0.04), 1, (duration * 0.30).roundToDouble()],
    [round2(fromX + delta * 0.10), 0, (duration * 0.45).roundToDouble()],
    [round2(toX), 0, duration.toDouble()],
  ];
  return sliderAnswerWithTrail(toX, trail);
}

/// 点击答案：按顺序，坐标已是图片像素；数量不足时未完成（返回 null）。
Object? clickAnswer(List<Offset> points, int expected) {
  if (expected <= 0 || points.length != expected) return null;
  return {
    'Click': [
      for (final p in points) [round2(p.dx), round2(p.dy)],
    ],
  };
}

/// PNG / data URI → 字节；失败返回 null。
Uint8List? decodeImageData(String? image) {
  if (image == null || image.isEmpty) return null;
  final comma = image.indexOf(',');
  final payload =
      image.startsWith('data:') && comma != -1 ? image.substring(comma + 1) : image;
  try {
    return base64Decode(payload);
  } catch (_) {
    return null;
  }
}

/// 从 PNG 头部同步读取原始宽高（poster 返回的验证码图固定为 PNG）。
Size? pngSize(Uint8List bytes) {
  const signature = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
  if (bytes.length < 24) return null;
  for (var i = 0; i < signature.length; i++) {
    if (bytes[i] != signature[i]) return null;
  }
  // 首块必须是 IHDR：bytes 12..15 = 'IHDR'，16..23 = width/height 大端。
  if (bytes[12] != 0x49 || bytes[13] != 0x48 || bytes[14] != 0x44 || bytes[15] != 0x52) {
    return null;
  }
  final width = (bytes[16] << 24) | (bytes[17] << 16) | (bytes[18] << 8) | bytes[19];
  final height = (bytes[20] << 24) | (bytes[21] << 16) | (bytes[22] << 8) | bytes[23];
  if (width <= 0 || height <= 0) return null;
  return Size(width.toDouble(), height.toDouble());
}
