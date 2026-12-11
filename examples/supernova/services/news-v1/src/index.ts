import {
  ActorRef,
  defineAction,
  defineEvent,
  defineModule,
  defineService,
  handle,
  r,
  type Service,
} from "@niyam/core";
import { Release, supernovaCore } from "@supernova/core-v1";

/**
 * Publish a post to a game's news feed, as whoever the principal acts as.
 *
 * v2 (Winter) renames `body` to `content` and adds `tags`. The rename can't be
 * derived, so both directions are written by hand; `tags` is filled by its default.
 */
export const publishPost = defineAction("news.post.publish")
  .version(
    1,
    {
      input: r.object({
        gameId: r.string({ minLength: 1 }),
        title: r.string({ minLength: 1 }),
        body: r.string(),
      }),
      output: r.object({ postId: r.string() }),
    },
    { since: Release.Launch },
  )
  .version(
    2,
    {
      input: r.object({
        gameId: r.string({ minLength: 1 }),
        title: r.string({ minLength: 1 }),
        content: r.string(),
        tags: r.array(r.string({ minLength: 1 })).default([]),
      }),
      output: r.object({ postId: r.string() }),
    },
    {
      since: Release.Winter,
      input: {
        up: ({ body, ...rest }) => ({ ...rest, content: body }),
        down: ({ content, tags: _tags, ...rest }) => ({ ...rest, body: content }),
      },
    },
  );

export const postPublished = defineEvent("news.post.published", {
  description: "A post appeared in a game's news feed.",
})
  .version(
    1,
    r.object({
      postId: r.string(),
      gameId: r.string(),
      title: r.string(),
      body: r.string(),
      author: ActorRef.v(1),
    }),
    { since: Release.Launch },
  )
  .version(
    2,
    r.object({
      postId: r.string(),
      gameId: r.string(),
      title: r.string(),
      content: r.string(),
      tags: r.array(r.string()).default([]),
      author: ActorRef.v(1),
    }),
    {
      since: Release.Winter,
      up: ({ body, ...rest }) => ({ ...rest, content: body }),
      down: ({ content, tags: _tags, ...rest }) => ({ ...rest, body: content }),
    },
  );

export const newsModule = defineModule({
  name: "supernova.news",
  imports: [supernovaCore],
  definitions: [publishPost, postPublished],
});

export interface News {
  readonly service: Service;
}

export function createNewsService(): News {
  let nextId = 1;
  const service = defineService({
    module: newsModule,
    handlers: [
      handle(publishPost, (input, ctx) => {
        const postId = `post_${nextId++}`;
        ctx.emit(postPublished, { postId, ...input, author: ctx.attributedTo });
        return { postId };
      }),
    ],
  });
  return { service };
}
