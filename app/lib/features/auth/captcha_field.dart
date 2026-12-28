import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/material.dart';

import 'auth_repository.dart';
import 'captcha_interaction.dart';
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
  Offset? _reticle;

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
    _reticle = null;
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

  // ── 键盘/读屏：滑块、旋转、点击统一入口 ───────────────────
  KeyEventResult _onKeyEvent(FocusNode node, KeyEvent event) {
    final action = captchaKeyAction(event);
    final imageSize = _imageSize;
    if (action == null || imageSize == null) return KeyEventResult.ignored;
    if (_type == 'slider') {
      final maxX = math.max(0.0, imageSize.width - _puzzleW);
      if (action == CaptchaKeyAction.left || action == CaptchaKeyAction.down) {
        _setSlider(_sliderX - 10);
      } else if (action == CaptchaKeyAction.right ||
          action == CaptchaKeyAction.up) {
        _setSlider(_sliderX + 10);
      } else if (action == CaptchaKeyAction.home) {
        _setSlider(0);
      } else if (action == CaptchaKeyAction.end) {
        _setSlider(maxX);
      } else {
        return KeyEventResult.ignored;
      }
      return KeyEventResult.handled;
    }
    if (_type == 'rotate') {
      if (action == CaptchaKeyAction.left || action == CaptchaKeyAction.down) {
        _setRotate(_rotDeg - 5);
      } else if (action == CaptchaKeyAction.right ||
          action == CaptchaKeyAction.up) {
        _setRotate(_rotDeg + 5);
      } else if (action == CaptchaKeyAction.home) {
        _setRotate(0);
      } else if (action == CaptchaKeyAction.end) {
        _setRotate(180);
      } else {
        return KeyEventResult.ignored;
      }
      return KeyEventResult.handled;
    }
    if (_type == 'click') {
      if (action == CaptchaKeyAction.left) {
        _moveReticle(-10, 0);
      } else if (action == CaptchaKeyAction.right) {
        _moveReticle(10, 0);
      } else if (action == CaptchaKeyAction.up) {
        _moveReticle(0, -10);
      } else if (action == CaptchaKeyAction.down) {
        _moveReticle(0, 10);
      } else if (action == CaptchaKeyAction.activate) {
        _addKeyboardClick();
      } else if (action == CaptchaKeyAction.undo) {
        _undoClick();
      } else {
        return KeyEventResult.ignored;
      }
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  void _setSlider(double target) {
    final info = _info;
    final imageSize = _imageSize;
    if (info == null || imageSize == null) return;
    final maxX = math.max(0.0, imageSize.width - _puzzleW);
    final next = target.clamp(0.0, maxX).toDouble();
    if (next == _sliderX) return;
    final from = _sliderX;
    setState(() => _sliderX = next);
    _emit(info, keyboardSliderAnswer(from, next, 0));
  }

  void _setRotate(double deg) {
    final info = _info;
    if (info == null) return;
    final next = wrapDeg(deg);
    if (next == _rotDeg) return;
    setState(() => _rotDeg = next);
    _emit(info, rotateAnswer(_rotDeg));
  }

  void _moveReticle(double dx, double dy) {
    final size = _imageSize;
    if (size == null) return;
    final current = _reticle ?? Offset(size.width / 2, size.height / 2);
    final next = Offset(
      (current.dx + dx).clamp(0.0, size.width).toDouble(),
      (current.dy + dy).clamp(0.0, size.height).toDouble(),
    );
    setState(() => _reticle = next);
  }

  void _addKeyboardClick() {
    final info = _info;
    final imageSize = _imageSize;
    if (info == null || imageSize == null) return;
    if (_clickPoints.length >= _targets.length) return;
    final point = _reticle ?? Offset(imageSize.width / 2, imageSize.height / 2);
    setState(() => _clickPoints = [..._clickPoints, point]);
    _emit(info, clickAnswer(_clickPoints, _targets.length));
  }

  void _onClickFocusChange(bool focused) {
    final imageSize = _imageSize;
    if (!mounted || imageSize == null) return;
    setState(() {
      _reticle = focused
          ? (_reticle ?? Offset(imageSize.width / 2, imageSize.height / 2))
          : null;
    });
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
    return buildCaptchaInteraction(
      context: context,
      boxKey: _boxKey,
      type: _type,
      imageBytes: imageBytes,
      imageSize: imageSize,
      sliderX: _sliderX,
      puzzleBytes: _puzzleBytes,
      puzzleSize: _puzzleSize,
      puzzleW: _puzzleW,
      rotDeg: _rotDeg,
      clickPoints: _clickPoints,
      clickTargetCount: _targets.length,
      reticle: _reticle,
      onKeyEvent: _onKeyEvent,
      onFocusChange: _onClickFocusChange,
      onSliderAdjust: (delta) => _setSlider(_sliderX + delta),
      onRotateAdjust: (delta) => _setRotate(_rotDeg + delta),
      onClickActivate: _addKeyboardClick,
      onPieceDown: _onPieceDown,
      onPieceMove: _onPieceMove,
      onPieceEnd: _finishSliderDrag,
      onRotateDown: _onRotateDown,
      onRotateMove: _onRotateMove,
      onRotateEnd: _finishRotate,
      onImagePointerDown: _onImagePointerDown,
    );
  }
}
