import { Link } from '@tanstack/react-router'
import { ArrowRight } from 'lucide-react'

/** From the profile to the person's own accounts, MCP servers and vault. */
export function ConnectionsLink() {
  return (
    <section className="profile__section" aria-labelledby="your-connections">
      <div className="profile__text">
        <h3 id="your-connections">Your connections</h3>
        <p className="faint small">
          Your own accounts, MCP servers and vault, for the agents you manage.
        </p>
      </div>
      <Link to="/connections" className="btn btn--sm">
        Open <ArrowRight />
      </Link>
    </section>
  )
}
