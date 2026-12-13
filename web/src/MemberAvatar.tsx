import { Fragment, useState } from 'react'
import type { BoardUser } from './api.ts'
import { avatarPresentation } from './memberAvatar.ts'

export default function MemberAvatar({ member }: { member: BoardUser }) {
  const [failedSrc, setFailedSrc] = useState<string>()
  const avatar = avatarPresentation(member, true, failedSrc)
  if (!avatar) return null
  return (
    <span className="member-avatar" aria-hidden="true">
      {avatar.initials}
      {avatar.src && <img src={avatar.src} alt="" draggable={false} loading="lazy"
        referrerPolicy="no-referrer" onError={() => setFailedSrc(avatar.src)} />}
    </span>
  )
}

export function AssigneeNames({ ids, members }: { ids: string[]; members?: ReadonlyMap<string, BoardUser> }) {
  if (!members) return ids.join(', ')
  return ids.map((id, index) => {
    const member = members.get(id)
    return (
      <Fragment key={index}>
        {index > 0 && ', '}
        {member && (member.github || member.gitlab)
          ? <span className="assignee-with-avatar"><MemberAvatar member={member} />{id}</span>
          : id}
      </Fragment>
    )
  })
}
