## Run in an empty Godot project after importing examples/godot-lods.json.
extends SceneTree

func _initialize() -> void:
    verify.call_deferred()

func verify() -> void:
    var packed := load("res://chair/prop.tscn") as PackedScene
    if packed == null:
        quit(1)
        return
    var chair := packed.instantiate() as Node3D
    root.add_child(chair)
    chair.position = Vector3(2, 0, -3)
    chair.rotate_y(0.5)
    await physics_frame
    await physics_frame
    var bodies := chair.find_children("*", "StaticBody3D", true, false)
    var shapes := chair.find_children("*", "CollisionShape3D", true, false)
    var space := root.world_3d.direct_space_state
    var seat := space.intersect_ray(PhysicsRayQueryParameters3D.create(
        chair.to_global(Vector3(0, 2, 0)), chair.to_global(Vector3(0, -1, 0))))
    var gap := space.intersect_ray(PhysicsRayQueryParameters3D.create(
        chair.to_global(Vector3(0, 0.2, 2)), chair.to_global(Vector3(0, 0.2, -2))))
    if bodies.size() != 1 or shapes.is_empty() or seat.is_empty() or not gap.is_empty():
        push_error("Expected one solid seat and open space between the legs")
        quit(1)
        return
    var center: Vector3
    var previous := 2147483647
    for i in range(3):
        var level := chair.get_node_or_null("LOD%d" % i)
        if level == null or level.get_child_count() != shapes.size():
            push_error("Missing visual parts at LOD%d" % i)
            quit(1)
            return
        var triangles := 0
        for child in level.get_children():
            var part := child as MeshInstance3D
            if part == null or part.visibility_range_begin != [0, 5, 15][i] \
                or part.visibility_range_end != [5, 15, 0][i]:
                push_error("Incorrect visibility ranges at LOD%d" % i)
                quit(1)
                return
            var origin := part.to_global(part.custom_aabb.get_center())
            if i == 0 and part.get_index() == 0:
                center = origin
            if not origin.is_equal_approx(center) or not part.custom_aabb.has_volume():
                push_error("Out-of-sync switch point for " + str(part.get_path()))
                quit(1)
                return
            triangles += part.mesh.get_faces().size() / 3
        print("LOD", i, " meshes=", level.get_child_count(), " triangles=", triangles)
        if triangles <= 0 or triangles >= previous:
            push_error("Expected fewer triangles at LOD%d" % i)
            quit(1)
            return
        previous = triangles
    print("Shared collision shapes=", shapes.size(), " center=", center)
    quit(0)
