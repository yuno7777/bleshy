## Run in a temporary Godot project after importing the two chair GLBs.
extends SceneTree

func _initialize() -> void:
    verify.call_deferred()

func verify() -> void:
    for mode in ["box", "part_boxes"]:
        var packed := load("res://" + mode + ".glb") as PackedScene
        if packed == null:
            quit(1)
            return
        var chair := packed.instantiate()
        root.add_child(chair)
        await physics_frame
        await physics_frame
        var bodies := chair.find_children("*", "StaticBody3D", true, false)
        var shapes := chair.find_children("*", "CollisionShape3D", true, false)
        var meshes := chair.find_children("*", "MeshInstance3D", true, false)
        var space := root.world_3d.direct_space_state
        var seat := space.intersect_ray(PhysicsRayQueryParameters3D.create(
            Vector3(0, 2, 0), Vector3(0, -1, 0)))
        var gap := space.intersect_ray(PhysicsRayQueryParameters3D.create(
            Vector3(0, 0.2, 2), Vector3(0, 0.2, -2)))
        print(mode, " visuals=", meshes.size(), " bodies=", bodies.size(),
            " shapes=", shapes.size(), " seat_hit=", not seat.is_empty(),
            " open_below_seat=", gap.is_empty())
        if bodies.size() != 1 or shapes.is_empty() or meshes.is_empty() \
            or seat.is_empty() or gap.is_empty() != (mode == "part_boxes"):
            quit(1)
            return
        chair.free()
    quit(0)
