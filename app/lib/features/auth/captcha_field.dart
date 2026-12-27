import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' show Offset, Size;

import 'package:flutter/material.dart';

import 'auth_repository.dart';
import 'captcha_models.dart';
import 'captcha_widgets.dart';

export 'captcha_models.dart' show CaptchaInput;

class CaptchaField extends StatefulWidget {
  const CaptchaField({
    super.key,
    required this.repository,
    required this.onChanged,
    this.onUserEdit,
    this.errorText,
    this.resetToken = 0,
  });

  final AuthRepository repository;
  final ValueChanged<CaptchaInput> onChanged;
  final VoidCallback? onUserEdit;
  final String? errorText;
  final int resetToken;

  @override
  State<CaptchaField> createState() => _CaptchaFieldState();
}

class _CaptchaFieldState extends State<CaptchaField> {
  final _boxKey = GlobalKey();

  bool _loading = true;
  String? _loadError;
  int _loadSeq = 0;
  CaptchaInfo? _info;
  Uint8List? _imageBytes;
  Size? _imageSize;
  String _type = '';

  double _sliderX = 0;
  double _puzzleW = 50;
  Uint8List? _puzzleBytes;
  Size? _puzzleSize;
  SliderDrag? _sliderDrag;

  double _rotDeg = 0;
  RotateDrag? _rotDrag;

  List<ClickTarget> _targets = const [];
  List<Offset> _clickPoints = const [];

  @override
  void initState() {
    super.initState();
    _load(initial: true);
  }

  @override
  void didUpdateWidget(CaptchaField oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.resetToken != widget.resetToken ||
        oldWidget.repository != widget.repository) {
      // 等当前构建结束再重置，避免在 build 期间触发父级 setState。
      Future<void>.microtask(() {
        if (mounted) _load();
      });
    }
  }

  @override
  void dispose() {
    _loadSeq++;
    super.dispose();
  }

  Future<void> _load({bool initial = false}) async {
    final seq = ++_loadSeq;
    if (!initial) {
      setState(() {
        _loading = true;
        _loadError = null;
        _info = null;
        _resetInteraction();
      });
    }
    CaptchaInfo? info;
    var failed = false;
    try {
      info = await widget.repository.fetchCaptcha();
    } catch (_) {
      failed = true;
    }
    if (!mounted || seq != _loadSeq) return;
    final loaded = info;
    if (failed || loaded == null) {
      setState(() {
        _loading = false;
        _loadError = '验证码加载失败，请重试';
      });
      widget.onChanged(const CaptchaInput.disabled());
      return;
    }
    if (!loaded.enabled) {
      setState(() {
        _loading = false;
        _info = loaded;
      });
      widget.onChanged(const CaptchaInput.disabled());
      return;
    }
    var prepared = false;
    setState(() {
      _loading = false;
      _info = loaded;
      _resetInteraction();
      prepared = _prepare(loaded);
      if (!prepared) {
        _info = null;
        _loadError = '验证码数据异常，请重试';
      }
    });
    widget.onChanged(
      prepared
          ? CaptchaInput(
              enabled: true,
              captchaId: loaded.captchaId ?? '',
              captcha: null,
            )
          : const CaptchaInput.disabled(),
    );
  }

  void _resetInteraction() {
    _imageBytes = null;
    _imageSize = null;
    _type = '';
    _sliderX = 0;
    _puzzleW = 50;
    _puzzleBytes = null;
    _puzzleSize = null;
    _sliderDrag = null;
    _rotDeg = 0;
    _rotDrag = null;
    _targets = const [];
    _clickPoints = const [];
  }

  bool _prepare(CaptchaInfo info) {
    final type = (info.type ?? '').toLowerCase();
    final imageBytes = decodeImageData(info.image);
    final imageSize = imageBytes == null ? null : pngSize(imageBytes);
    if (imageBytes == null || imageSize == null) return false;
    final extra = info.extra is Map
        ? Map<String, dynamic>.from(info.extra as Map)
        : const <String, dynamic>{};
    if (type == 'slider') {
      _puzzleW = (extra['puzzle_w'] as num?)?.toDouble() ?? 50;
      final puzzle = decodeImageData(extra['puzzle']?.toString());
      _puzzleBytes = puzzle;
      _puzzleSize = puzzle == null ? null : pngSize(puzzle);
    } else if (type == 'click') {
      final raw = extra['texts'];
      if (raw is! List) return false;
      final targets = <ClickTarget>[
        for (final item in raw)
          if (item is Map)
            ClickTarget(
              text: item['text']?.toString() ?? '',
              order: item['order'] is num ? (item['order'] as num).toInt() : 0,
              thumbBytes: decodeImageData(item['thumb']?.toString()),
            ),
      ]..sort((a, b) => a.order.compareTo(b.order));
      if (targets.isEmpty) return false;
      _targets = targets;
    } else if (type != 'rotate') {
      return false;
    }
    _type = type;
    _imageBytes = imageBytes;
    _imageSize = imageSize;
    return true;
  }

  void _emit(CaptchaInfo info, Object? captcha) {
    widget.onUserEdit?.call();
    widget.onChanged(
      CaptchaInput(
        enabled: true,
        captchaId: info.captchaId ?? '',
        captcha: captcha,
      ),
    );
  }

  RenderBox? _box() {
    final renderObject = _boxKey.currentContext?.findRenderObject();
    return renderObject is RenderBox && renderObject.hasSize ? renderObject : null;
  }

  // ── 滑块：拖动拼图块（同时记录轨迹） ─────────────────────
  void _onPieceDown(PointerDownEvent event) {
    if (_sliderDrag != null) return;
    final box = _box();
    final imageSize = _imageSize;
    if (box == null || imageSize == null) return;
    final local = box.globalToLocal(event.position);
    _sliderDrag = SliderDrag(
      startGlobal: event.position,
      startX: _sliderX,
      stopwatch: Stopwatch()..start(),
      trail: [TrailSample(local.dx, local.dy, 0)],
    );
  }

  void _onPieceMove(PointerMoveEvent event) {
    final drag = _sliderDrag;
    final box = _box();
    final imageSize = _imageSize;
    if (drag == null || box == null || imageSize == null) return;
    final local = box.globalToLocal(event.position);
    drag.trail.add(
      TrailSample(local.dx, local.dy, drag.stopwatch.elapsedMicroseconds / 1000),
    );
    final scale =
        imageSize.width > 0 && box.size.width > 0 ? box.size.width / imageSize.width : 1.0;
    final maxX = math.max(0.0, imageSize.width - _puzzleW);
    final next = (drag.startX + (event.position.dx - drag.startGlobal.dx) / scale)
        .clamp(0.0, maxX)
        .toDouble();
    if (next != _sliderX) setState(() => _sliderX = next);
  }

  void _finishSliderDrag(Offset globalPosition) {
    final drag = _sliderDrag;
    final info = _info;
    final box = _box();
    final imageSize = _imageSize;
    if (drag == null || info == null || box == null || imageSize == null) return;
    _sliderDrag = null;
    final local = box.globalToLocal(globalPosition);
    drag.trail.add(
      TrailSample(local.dx, local.dy, drag.stopwatch.elapsedMicroseconds / 1000),
    );
    drag.stopwatch.stop();
    final trail = toTrail(drag.trail, displaySize: box.size, naturalSize: imageSize);
    _emit(info, sliderAnswerWithTrail(_sliderX, trail));
  }

  // ── 旋转：拖动图片 ──────────────────────────────────────
  double _angleAt(Offset globalPosition, RenderBox box) {
    final center = box.localToGlobal(box.size.center(Offset.zero));
    return math.atan2(globalPosition.dy - center.dy, globalPosition.dx - center.dx) *
        180 /
        math.pi;
  }

  void _onRotateDown(PointerDownEvent event) {
    if (_rotDrag != null) return;
    final box = _box();
    if (box == null) return;
    _rotDrag = RotateDrag(
      startAngle: _angleAt(event.position, box),
      startDeg: _rotDeg,
    );
  }

  void _onRotateMove(PointerMoveEvent event) {
    final drag = _rotDrag;
    final box = _box();
    if (drag == null || box == null) return;
    final next = wrapDeg(
      drag.startDeg + (_angleAt(event.position, box) - drag.startAngle),
    );
    if (next != _rotDeg) setState(() => _rotDeg = next);
  }

  void _finishRotate() {
    if (_rotDrag == null) return;
    _rotDrag = null;
    final info = _info;
    if (info == null) return;
    _emit(info, rotateAnswer(_rotDeg));
  }

  // ── 点击：按提示顺序点图 ────────────────────────────────
  void _onImagePointerDown(PointerDownEvent event) {
    final info = _info;
    final box = _box();
    final imageSize = _imageSize;
    if (info == null || box == null || imageSize == null) return;
    if (_clickPoints.length >= _targets.length) return;
    final local = box.globalToLocal(event.position);
    final point = toImagePoint(local.dx, local.dy, box.size, imageSize);
    setState(
      () => _clickPoints = [..._clickPoints, Offset(point[0], point[1])],
    );
    _emit(info, clickAnswer(_clickPoints, _targets.length));
  }

  void _undoClick() {
    final info = _info;
    if (info == null || _clickPoints.isEmpty) return;
    setState(
      () => _clickPoints = _clickPoints.sublist(0, _clickPoints.length - 1),
    );
    _emit(info, clickAnswer(_clickPoints, _targets.length));
  }

  @override
  Widget build(BuildContext context) {
    if (_loading) return const CaptchaLoadingView();
    if (_loadError != null) {
      return CaptchaErrorView(
        message: _loadError!,
        errorText: widget.errorText,
        onRetry: _load,
      );
    }
    final info = _info;
    final imageBytes = _imageBytes;
    final imageSize = _imageSize;
    if (info == null || !info.enabled || imageBytes == null || imageSize == null) {
      return const SizedBox.shrink();
    }
    final colorScheme = Theme.of(context).colorScheme;
    return Column(
      key: const Key('captcha_answer'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          captchaHintFor(_type),
          style: Theme.of(context)
              .textTheme
              .bodySmall
              ?.copyWith(color: colorScheme.onSurfaceVariant),
        ),
        if (_type == 'click' && _targets.isNotEmpty) ...[
          const SizedBox(height: 6),
          CaptchaTargetsView(targets: _targets),
        ],
        const SizedBox(height: 6),
        _buildInteraction(context, imageBytes, imageSize),
        const SizedBox(height: 4),
        CaptchaFooter(
          onRefresh: _load,
          onUndo: _undoClick,
          showUndo: _type == 'click' && _clickPoints.isNotEmpty,
          errorText: widget.errorText,
        ),
      ],
    );
  }

  Widget _buildInteraction(
    BuildContext context,
    Uint8List imageBytes,
    Size imageSize,
  ) {
    final colorScheme = Theme.of(context).colorScheme;
    return LayoutBuilder(
      builder: (context, constraints) {
        final maxWidth =
            constraints.maxWidth.isFinite ? constraints.maxWidth : imageSize.width;
        final scale = imageSize.width > 0 && maxWidth < imageSize.width
            ? maxWidth / imageSize.width
            : 1.0;
        final display = Size(imageSize.width * scale, imageSize.height * scale);
        final image = Image.memory(
          imageBytes,
          width: display.width,
          height: display.height,
          fit: BoxFit.fill,
          gaplessPlayback: true,
          errorBuilder: (_, _, _) => ColoredBox(
            color: colorScheme.surfaceContainerHighest,
            child: const Center(child: Icon(Icons.broken_image_outlined)),
          ),
        );

        if (_type == 'rotate') {
          return Listener(
            key: const Key('captcha_rotate_image'),
            behavior: HitTestBehavior.opaque,
            onPointerDown: _onRotateDown,
            onPointerMove: _onRotateMove,
            onPointerUp: (_) => _finishRotate(),
            onPointerCancel: (_) => _finishRotate(),
            child: SizedBox(
              key: _boxKey,
              width: display.width,
              height: display.height,
              child: Transform.rotate(
                angle: _rotDeg * math.pi / 180,
                child: image,
              ),
            ),
          );
        }

        if (_type == 'click') {
          return Listener(
            key: const Key('captcha_click_image'),
            behavior: HitTestBehavior.opaque,
            onPointerDown: _onImagePointerDown,
            child: SizedBox(
              key: _boxKey,
              width: display.width,
              height: display.height,
              child: Stack(
                children: [
                  Positioned.fill(child: image),
                  for (var i = 0; i < _clickPoints.length; i++)
                    Positioned(
                      left: _clickPoints[i].dx * scale - 9,
                      top: _clickPoints[i].dy * scale - 9,
                      child: IgnorePointer(
                        child: Container(
                          width: 18,
                          height: 18,
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: colorScheme.primary,
                            shape: BoxShape.circle,
                          ),
                          child: Text(
                            '${i + 1}',
                            style: TextStyle(
                              color: colorScheme.onPrimary,
                              fontSize: 12,
                              height: 1.1,
                            ),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ),
          );
        }

        final puzzleSize = _puzzleSize ?? Size(_puzzleW, _puzzleW);
        final puzzleWidth = puzzleSize.width * scale;
        final puzzleHeight = puzzleSize.height * scale;
        final piece = _puzzleBytes != null
            ? Image.memory(
                _puzzleBytes!,
                fit: BoxFit.fill,
                gaplessPlayback: true,
                errorBuilder: (_, _, _) => ColoredBox(
                  color: colorScheme.primary.withValues(alpha: 0.4),
                ),
              )
            : ColoredBox(
                color: colorScheme.primary.withValues(alpha: 0.4),
                child: const Icon(Icons.drag_indicator, size: 20),
              );
        return KeyedSubtree(
          key: const Key('captcha_slider_image'),
          child: SizedBox(
            key: _boxKey,
            width: display.width,
            height: display.height,
            child: Stack(
              clipBehavior: Clip.hardEdge,
              children: [
                Positioned.fill(child: image),
                Positioned(
                  left: _sliderX * scale,
                  top: (display.height - puzzleHeight) / 2,
                  width: puzzleWidth,
                  height: puzzleHeight,
                  child: Listener(
                    key: const Key('captcha_slider_piece'),
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: _onPieceDown,
                    onPointerMove: _onPieceMove,
                    onPointerUp: (event) => _finishSliderDrag(event.position),
                    onPointerCancel: (event) => _finishSliderDrag(event.position),
                    child: piece,
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}
