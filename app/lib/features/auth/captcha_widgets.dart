import 'package:flutter/material.dart';

import 'captcha_models.dart';

String captchaHintFor(String type) => switch (type) {
      'click' => '按顺序点击图中的提示项',
      'rotate' => '拖动旋转图片至正确方向',
      _ => '拖动滑块完成拼图',
    };

class CaptchaLoadingView extends StatelessWidget {
  const CaptchaLoadingView({super.key});

  @override
  Widget build(BuildContext context) {
    return const Padding(
      key: Key('captcha_loading'),
      padding: EdgeInsets.symmetric(vertical: 8),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(
            width: 16,
            height: 16,
            child: CircularProgressIndicator(strokeWidth: 2),
          ),
          SizedBox(width: 8),
          Text('正在加载验证码…'),
        ],
      ),
    );
  }
}

class CaptchaErrorView extends StatelessWidget {
  const CaptchaErrorView({
    super.key,
    required this.message,
    required this.onRetry,
    this.errorText,
  });

  final String message;
  final String? errorText;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            Icon(Icons.error_outline, size: 18, color: colorScheme.error),
            const SizedBox(width: 6),
            Expanded(
              child: Text(
                message,
                key: const Key('captcha_error'),
                style: TextStyle(color: colorScheme.error),
              ),
            ),
          ],
        ),
        if (errorText != null)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Text(
              errorText!,
              style: TextStyle(color: colorScheme.error, fontSize: 12),
            ),
          ),
        Align(
          alignment: Alignment.centerLeft,
          child: OutlinedButton.icon(
            key: const Key('captcha_retry'),
            onPressed: onRetry,
            icon: const Icon(Icons.refresh, size: 18),
            label: const Text('重试'),
          ),
        ),
      ],
    );
  }
}

class CaptchaTargetsView extends StatelessWidget {
  const CaptchaTargetsView({super.key, required this.targets});

  final List<ClickTarget> targets;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return Wrap(
      spacing: 4,
      runSpacing: 4,
      children: [
        for (final target in targets)
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
            decoration: BoxDecoration(
              border: Border.all(color: colorScheme.outlineVariant),
              borderRadius: BorderRadius.circular(4),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text('${target.order}. '),
                if (target.thumbBytes != null)
                  Image.memory(
                    target.thumbBytes!,
                    height: 16,
                    width: 16,
                    fit: BoxFit.contain,
                    gaplessPlayback: true,
                  )
                else
                  Text(target.text),
              ],
            ),
          ),
      ],
    );
  }
}

class CaptchaFooter extends StatelessWidget {
  const CaptchaFooter({
    super.key,
    required this.onRefresh,
    required this.onUndo,
    required this.showUndo,
    this.errorText,
  });

  final VoidCallback onRefresh;
  final VoidCallback onUndo;
  final bool showUndo;
  final String? errorText;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Wrap(
          spacing: 4,
          runSpacing: 2,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            TextButton.icon(
              key: const Key('captcha_refresh'),
              onPressed: onRefresh,
              icon: const Icon(Icons.refresh, size: 18),
              label: const Text('换一张'),
            ),
            if (showUndo)
              TextButton.icon(
                key: const Key('captcha_undo'),
                onPressed: onUndo,
                icon: const Icon(Icons.undo, size: 18),
                label: const Text('撤销'),
              ),
          ],
        ),
        if (errorText != null)
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Text(
              errorText!,
              key: const Key('captcha_error_text'),
              style: TextStyle(
                color: Theme.of(context).colorScheme.error,
                fontSize: 12,
              ),
            ),
          ),
      ],
    );
  }
}
