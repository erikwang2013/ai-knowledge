import 'package:flutter/material.dart';

import 'models.dart';

class DocDetailHeader extends StatelessWidget {
  const DocDetailHeader({
    super.key,
    required this.doc,
    required this.busy,
    required this.onRetry,
    required this.onReindex,
    required this.onRetrievalTest,
  });

  final KbDocument doc;
  final bool busy;
  final VoidCallback onRetry;
  final VoidCallback onReindex;
  final VoidCallback onRetrievalTest;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final statusColor = switch (doc.status) {
      3 => Colors.green.shade700,
      4 => scheme.error,
      _ => scheme.primary,
    };
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    doc.title.isEmpty ? '未命名文档' : doc.title,
                    key: const Key('doc_detail_title'),
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                ),
                const SizedBox(width: 8),
                Text(
                  doc.statusLabel,
                  key: const Key('doc_detail_status'),
                  style: TextStyle(
                    color: statusColor,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ],
            ),
            if (doc.error.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 4),
                child: Text(
                  doc.error,
                  key: const Key('doc_detail_error'),
                  style: TextStyle(color: scheme.error, fontSize: 12),
                ),
              ),
            const SizedBox(height: 8),
            Wrap(
              spacing: 8,
              runSpacing: 4,
              children: [
                if (doc.isFailed)
                  TextButton(
                    key: const Key('doc_retry_button'),
                    onPressed:
                        busy ? null : onRetry,
                    child: const Text('重试'),
                  ),
                TextButton(
                  key: const Key('doc_reindex_button'),
                  onPressed: busy ? null : onReindex,
                  child: const Text('重建索引'),
                ),
                OutlinedButton(
                  key: const Key('doc_retrieval_test_button'),
                  onPressed: onRetrievalTest,
                  child: const Text('检索测试'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
