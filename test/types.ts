// Type checks the TypeScript `cargo test --test generate` writes to test/generated, with
// `npx typescript tsc -p test`. Node isn't involved, so nothing here imports `node:*`.
import { channels, events, type BroadcastChannel, type BroadcastEvents } from './generated/broadcast.ts'
import { PostStatus } from './generated/enums.ts'
import type { PageName, PageProps, SharedProps } from './generated/pages.ts'
import { blog, users } from './generated/routes/index.ts'

export const page: PageName = 'users/Show'
export const props: PageProps<'users/Show'> = { user: { id: 1, email: null, status: 'draft' } }
export const shared: SharedProps = { name: 'Laravel' }
export const status: PostStatus = PostStatus.InReview

export const payload: BroadcastEvents[typeof events.OrderShipped] = { order_id: 1, status: 'published' }
export const echo: Events['.order.cancelled'] = {}
export const channel: BroadcastChannel = channels.users(7).notifications

export const byModel = users.show({ user: { id: 7, name: 'Taylor' } })
export const bySlug = blog.show({ post: { slug: 'hello-world' } })
// @ts-expect-error a post is found by its slug, which this one lacks
export const missingSlug = blog.show({ post: { id: 1 } })
