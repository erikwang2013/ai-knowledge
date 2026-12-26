import 'package:flutter/material.dart';

import 'models.dart';

String chunkPreview(String content) {
  final flat = content.replaceAll(RegExp(r'\s+'), ' ').trim();
  return flat.length <= 120 ? flat : '${flat.substring(0, 120)}…';
}

class ChunkTile extends StatelessWidget {
  const ChunkTile({
    super.key,
    required this.chunk,
    required this.toggling,
    required this.onToggle,
    required this.onEdit,
    required this.onDelete,
  });

  final ChunkInfo chunk;
  final bool toggling;
  final ValueChanged<bool> onToggle;
  final VoidCallback onEdit;
  final VoidCallback onDelete;

  @override
  Widget build(BuildContext context) {
    return Card(
      key: Key('chunk_item_${chunk.id}'),
      margin: const EdgeInsets.symmetric(vertical: 4),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 8, 4, 4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    chunk.headingPath.isEmpty
                        ? '分块 ${chunk.ordinal + 1}'
                        : chunk.headingPath,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                ),
                Switch(
                  key: Key('chunk_toggle_${chunk.id}'),
                  value: chunk.enabled,
                  onChanged: toggling ? null : onToggle,
                ),
              ],
            ),
            Padding(
              padding: const EdgeInsets.only(right: 8),
              child: Text(
                chunkPreview(chunk.content),
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            Row(
              children: [
                Text(
                  '${chunk.tokenCount} tokens',
                  key: Key('chunk_tokens_${chunk.id}'),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
                const Spacer(),
                TextButton(
                  key: Key('chunk_edit_${chunk.id}'),
                  onPressed: onEdit,
                  child: const Text('编辑'),
                ),
                TextButton(
                  key: Key('chunk_delete_${chunk.id}'),
                  onPressed: onDelete,
                  child: const Text('删除'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
