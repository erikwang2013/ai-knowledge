import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'captcha_models.dart';

enum CaptchaKeyAction { left, right, up, down, home, end, activate, undo }

CaptchaKeyAction? captchaKeyAction(KeyEvent event) {
  if (event is! KeyDownEvent && event is! KeyRepeatEvent) return null;
  final key = event.logicalKey;
  if (key == LogicalKeyboardKey.arrowLeft) return CaptchaKeyAction.left;
  if (key == LogicalKeyboardKey.arrowRight) return CaptchaKeyAction.right;
  if (key == LogicalKeyboardKey.arrowUp) return CaptchaKeyAction.up;
  if (key == LogicalKeyboardKey.arrowDown) return CaptchaKeyAction.down;
  if (key == LogicalKeyboardKey.home) return CaptchaKeyAction.home;
  if (key == LogicalKeyboardKey.end) return CaptchaKeyAction.end;
  if (key == LogicalKeyboardKey.enter ||
      key == LogicalKeyboardKey.numpadEnter ||
      key == LogicalKeyboardKey.space) {
    return CaptchaKeyAction.activate;
  }
  if (key == LogicalKeyboardKey.backspace ||
      key == LogicalKeyboardKey.delete) {
    return CaptchaKeyAction.undo;
  }
  return null;
}

/// 带焦点描边的语义容器：统一处理 Focus 键盘事件、语义标签/动作与聚焦边框。
class CaptchaFocusSurface extends StatelessWidget {
  const CaptchaFocusSurface({
    super.key,
    required this.semanticsKey,
    required this.label,
    required this.value,
    required this.hint,
    this.increasedValue,
    this.decreasedValue,
    this.onIncrease,
    this.onDecrease,
    this.onTap,
    this.button = false,
    this.slider = false,
    this.onKeyEvent,
    this.onFocusChange,
    required this.child,
  });

  final Key semanticsKey;
  final String label;
  final String value;
  final String hint;
  final String? increasedValue;
  final String? decreasedValue;
  final VoidCallback? onIncrease;
  final VoidCallback? onDecrease;
  final VoidCallback? onTap;
  final bool button;
  final bool slider;
  final KeyEventResult Function(FocusNode, KeyEvent)? onKeyEvent;
  final ValueChanged<bool>? onFocusChange;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Focus(
      onKeyEvent: onKeyEvent,
      onFocusChange: onFocusChange,
      child: Builder(
        builder: (context) {
          final focused = Focus.of(context).hasFocus;
          return Semantics(
            key: semanticsKey,
            container: true,
            excludeSemantics: true,
            button: button,
            slider: slider,
            focusable: true,
            focused: focused,
            label: label,
            value: value,
            hint: hint,
            increasedValue: increasedValue,
            decreasedValue: decreasedValue,
            onIncrease: onIncrease,
            onDecrease: onDecrease,
            onTap: onTap,
            child: Container(
              foregroundDecoration: focused
                  ? BoxDecoration(
                      border: Border.all(color: colorScheme.primary, width: 2),
                    )
                  : null,
              child: child,
            ),
          );
        },
      ),
    );
  }
}

Widget buildCaptchaInteraction({
  required BuildContext context,
  required GlobalKey boxKey,
  required String type,
  required Uint8List imageBytes,
  required Size imageSize,
  required double sliderX,
  required Uint8List? puzzleBytes,
  required Size? puzzleSize,
  required double puzzleW,
  required double rotDeg,
  required List<Offset> clickPoints,
  required int clickTargetCount,
  required Offset? reticle,
  required KeyEventResult Function(FocusNode, KeyEvent) onKeyEvent,
  required ValueChanged<bool> onFocusChange,
  required void Function(double) onSliderAdjust,
  required void Function(double) onRotateAdjust,
  required VoidCallback onClickActivate,
  required void Function(PointerDownEvent) onPieceDown,
  required void Function(PointerMoveEvent) onPieceMove,
  required void Function(Offset) onPieceEnd,
  required void Function(PointerDownEvent) onRotateDown,
  required void Function(PointerMoveEvent) onRotateMove,
  required VoidCallback onRotateEnd,
  required void Function(PointerDownEvent) onImagePointerDown,
}) {
  return LayoutBuilder(
    builder: (context, constraints) {
      final colorScheme = Theme.of(context).colorScheme;
      final maxWidth = constraints.maxWidth.isFinite
          ? constraints.maxWidth
          : imageSize.width;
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

      if (type == 'rotate') {
        return CaptchaFocusSurface(
          semanticsKey: const Key('captcha_rotate_semantics'),
          slider: true,
          label: '旋转验证码',
          value: '当前旋转 ${rotDeg.round()} 度',
          hint: '左右方向键旋转图片，Home 回正，End 转半圈',
          increasedValue: '当前旋转 ${wrapDeg(rotDeg + 5).round()} 度',
          decreasedValue: '当前旋转 ${wrapDeg(rotDeg - 5).round()} 度',
          onIncrease: () => onRotateAdjust(5),
          onDecrease: () => onRotateAdjust(-5),
          onKeyEvent: onKeyEvent,
          child: Listener(
            key: const Key('captcha_rotate_image'),
            behavior: HitTestBehavior.opaque,
            onPointerDown: onRotateDown,
            onPointerMove: onRotateMove,
            onPointerUp: (_) => onRotateEnd(),
            onPointerCancel: (_) => onRotateEnd(),
            child: SizedBox(
              key: boxKey,
              width: display.width,
              height: display.height,
              child: Transform.rotate(
                angle: rotDeg * math.pi / 180,
                child: image,
              ),
            ),
          ),
        );
      }

      if (type == 'click') {
        final clickValue = [
          '已选 ${clickPoints.length}/$clickTargetCount 个点',
          if (reticle != null)
            '准星位置 ${reticle.dx.round()}, ${reticle.dy.round()}',
        ].join('，');
        return CaptchaFocusSurface(
          semanticsKey: const Key('captcha_click_semantics'),
          button: true,
          label: '点击验证码图片',
          value: clickValue,
          hint: '方向键移动准星，回车或空格选点，退格删除上一个点',
          onTap: onClickActivate,
          onKeyEvent: onKeyEvent,
          onFocusChange: onFocusChange,
          child: Listener(
            key: const Key('captcha_click_image'),
            behavior: HitTestBehavior.opaque,
            onPointerDown: onImagePointerDown,
            child: SizedBox(
              key: boxKey,
              width: display.width,
              height: display.height,
              child: Stack(
                children: [
                  Positioned.fill(child: image),
                  if (reticle != null)
                    Positioned(
                      left: reticle.dx * scale - 12,
                      top: reticle.dy * scale - 12,
                      child: IgnorePointer(
                        child: SizedBox(
                          key: const Key('captcha_click_reticle'),
                          width: 24,
                          height: 24,
                          child: Stack(
                            alignment: Alignment.center,
                            children: [
                              Container(
                                width: 24,
                                height: 2,
                                color: colorScheme.primary,
                              ),
                              Container(
                                width: 2,
                                height: 24,
                                color: colorScheme.primary,
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  for (var i = 0; i < clickPoints.length; i++)
                    Positioned(
                      left: clickPoints[i].dx * scale - 9,
                      top: clickPoints[i].dy * scale - 9,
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
          ),
        );
      }

      final maxX = math.max(0.0, imageSize.width - puzzleW);
      final pieceSize = puzzleSize ?? Size(puzzleW, puzzleW);
      final puzzleWidth = pieceSize.width * scale;
      final puzzleHeight = pieceSize.height * scale;
      final piece = puzzleBytes != null
          ? Image.memory(
              puzzleBytes,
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
          key: boxKey,
          width: display.width,
          height: display.height,
          child: Stack(
            clipBehavior: Clip.hardEdge,
            children: [
              Positioned.fill(child: image),
              Positioned(
                left: sliderX * scale,
                top: (display.height - puzzleHeight) / 2,
                width: puzzleWidth,
                height: puzzleHeight,
                child: CaptchaFocusSurface(
                  semanticsKey: const Key('captcha_slider_semantics'),
                  slider: true,
                  label: '滑块验证码',
                  value: '拼图位置 ${sliderX.round()}',
                  hint: '左右方向键调整拼图位置，Home 回到起点，End 移到最右',
                  increasedValue:
                      '拼图位置 ${(sliderX + 10).clamp(0.0, maxX).round()}',
                  decreasedValue:
                      '拼图位置 ${(sliderX - 10).clamp(0.0, maxX).round()}',
                  onIncrease: () => onSliderAdjust(10),
                  onDecrease: () => onSliderAdjust(-10),
                  onKeyEvent: onKeyEvent,
                  child: Listener(
                    key: const Key('captcha_slider_piece'),
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: onPieceDown,
                    onPointerMove: onPieceMove,
                    onPointerUp: (event) => onPieceEnd(event.position),
                    onPointerCancel: (event) => onPieceEnd(event.position),
                    child: piece,
                  ),
                ),
              ),
            ],
          ),
        ),
      );
    },
  );
}
